//! The store: the Jarvis state in one JSON file, written atomically, plus the attachment bytes.
//!
//! `store.json` is `{schema, rev, hud, inbox, assets, hosts, gateway}`; the bytes of an
//! attachment live in `assets/<id>`. An older file is read as schema 13 and written as schema
//! 13 by the next commit: schema 1 (phase 1a, no `hosts`) gains the first start's hosts, schema 1
//! and 2 lose their `chase` command docs, schema 1 to 3 gain the gateway, off and with no
//! device, schema 1 to 4 gain `skills`, with no override, schema 1 to 5 lose their
//! `profiles` (user-flow P1: each repository is set up again) and keep the Run's repositories
//! (`run.workflows`' keys) as `run.repos`, and schema 1 to 6 (user-flow P2) lose their
//! `attach` Questions (each Item keeps its Worker; the next poll asks again) and the open
//! doubt cards of a plan (`plan_review::to_plan_cards`: each plan the user has not approved
//! is reviewed again for a Plan card), and each stored Setup layer's `copilot` row reads as its `review` row
//! (`repo_setup::review_of_copilot`), and schema 1 to 7 (user-flow P3) turn the Run into the
//! workspace ([`migrate_p3`]: a live Run becomes batch `run`, a stopped one starts nothing
//! again), and schema 1 to 8 (user-flow P4) move the Setup's step-shaped rows, the repository
//! settings' step values, the hand-off rule and the skill overrides into a `flows` doc per
//! repository, each Item's Track into its flow, and lose `skills` ([`p4`]), and schema 1 to 9
//! (user-flow P5) read each host's `agents` as on and each Setup with no `machines` row (the Tie
//! `All`), and a workspace with a batch, a connected repository or a second host has passed
//! setup at the migration's time (`migrate_p5`, D1): no first launch for an existing user, and
//! schema 1 to 10 (user-flow P6) read each paired device as paired with a code and the gateway's
//! "pair by itself" at its default (`migrate_p6`), and schema 1 to 11 (bounded resources) keep
//! each record of the session logs as it was, with no `madeAt`, `keptAt`, `branch` or `stages`
//! (`migrate_records`), and schema 1 to 12 (the Review desk) read with no review item
//! (`migrate_reviews`). Every change is one commit: the whole file is
//! rewritten through a temp file and a rename (see [`file`]), and the `rev` rises by one. The store is a plain
//! value; the engine's actor owns it, so there is one writer and no lock. Beside it,
//! `routing.jsonl` ([`routing_log`]) takes each commit's routing events, appended once the
//! commit landed, and rotates at 10 MiB; the store never reads it. An asset that no inbox doc and
//! no Question names, and that is over an hour old, is deleted by [`Store::collect_assets`]
//! (bounded resources: the store's files stay bounded). Ended work leaves `store.json` for
//! `archive/archive.jsonl` ([`archive`]) 30 days after its newest line (`domain::archive`):
//! [`Store::commit_patch`] writes the archive line of the work a Board commit names, then takes
//! that work out of the state in the same commit. A seed ([`Store::seed`]) marks what it wrote
//! (`domain::seeded`), and a release engine's start ([`Store::set_aside_seeded`]) keeps the
//! fixture docs it takes out of the inbox in `seeded-inbox.json`, which the store never reads
//! back (issue #15).

pub mod archive;
mod clock;
mod file;
mod fixture;
mod jsonl;
pub(crate) mod p4;
pub mod routing_log;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use indexmap::IndexMap;
use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use thiserror::Error;
use ts_rs::TS;

use crate::domain::archive::{self as domain_archive, Due};
use crate::domain::batch_report::{self, BatchCounts, BatchReport};
use crate::domain::repo_settings::{RaterAccess, RaterEffort};
use crate::domain::review_round::{ReviewRound, review_round_of};
use crate::domain::routing::{LadderStep, ModelClass};
use crate::domain::{
    AssetId, Device, DeviceId, Gateway, GatewaySettings, HostList, HudState, InboxDoc, InboxId,
    ItemId, Patch, QuestionId, Tier, Timestamp, inbox_names_asset, inbox_slice, merge,
    unread_rating,
};
use crate::domain::{
    Batch, BatchId, BatchState, CopilotRule, Iteration, NewItems, OldScope, Source, plan_review,
    repo_setup, seeded,
};
use crate::helper::clones::default_roots;
use p4::{flows_after_p4, migrate_p4};

pub use clock::{Clock, FixedClock, SystemClock};
pub use fixture::Fixture;

/// The file layout version `store.json` carries.
const SCHEMA: u32 = 13;
/// The layout before the Review desk: no Item has a `requestedReview`. It is read, and written
/// as [`SCHEMA`] by the next commit; every Item keeps what it held.
const SCHEMA_BEFORE_REVIEWS: u32 = 12;
/// The layout before the record of what Jarvis makes (bounded resources): each session-log
/// record has no `madeAt`, `keptAt`, `branch` or `stages`. It is read, and written as
/// [`SCHEMA`] by the next commit; a record keeps what it held, and none of the four is set.
const SCHEMA_BEFORE_RECORDS: u32 = 11;
/// The layout before the Remote HUD over Tailscale (user-flow P5): no device's `pairedBy`, no
/// gateway's `pairByItself`. It is read, and written as [`SCHEMA`] by the next commit.
const SCHEMA_BEFORE_REMOTE_HUD: u32 = 10;
/// The layout before the first launch (user-flow P4): no `setupPassed`, no host's `agents`, no
/// Setup's `machines` row. It is read, and written as [`SCHEMA`] by the next commit.
const SCHEMA_BEFORE_FIRST_LAUNCH: u32 = 9;
/// The layout with the Setup's step-shaped rows, the repository settings' eleven values, the
/// bundled skills' overrides (`skills`) and the Track (user-flow P3). It is read, and written as
/// [`SCHEMA`] by the next commit.
const SCHEMA_WITH_TRACKS: u32 = 8;
/// The layout with the Run (`hud.run`), its caps and wakes, `start` docs and the `stop`
/// command (user-flow P2). It is read, and written as [`SCHEMA`] by the next commit.
const SCHEMA_WITH_RUN: u32 = 7;
/// The layout with `attach` Questions, doubt cards and the Setup's `copilot` row (user-flow
/// P1). It is read, and written as [`SCHEMA`] by the next commit.
const SCHEMA_WITH_ATTACH: u32 = 6;
/// The layout with the workflow profiles: `profiles`, and the Run's `workflows`, each
/// repository to a Profile's name. It is read, and written as [`SCHEMA`] by the next commit.
const SCHEMA_WITH_PROFILES: u32 = 5;
/// The layout before the bundled skills' overrides: no `skills`. It is read, and written as
/// [`SCHEMA`] by the next commit.
const SCHEMA_WITHOUT_SKILLS: u32 = 4;
/// The layout before the gateway (Remote Part B): no `gateway`. It is read, and written as
/// [`SCHEMA`] by the next commit.
const SCHEMA_WITHOUT_GATEWAY: u32 = 3;
/// The layout with `chase` command docs, which the app no longer knows. It is read, and written
/// as [`SCHEMA`] by the next commit.
const SCHEMA_WITH_CHASE: u32 = 2;
/// The layout of phase 1a: no `hosts`, and `chase` command docs. It is read, and written as
/// [`SCHEMA`] by the next commit.
const SCHEMA_WITHOUT_HOSTS: u32 = 1;
/// The largest attachment, in bytes: 20 MiB.
pub const MAX_ASSET_BYTES: usize = 20 * 1024 * 1024;
const STORE_FILE: &str = "store.json";
const STORE_TMP: &str = "store.json.tmp";
/// Where a release engine keeps the fixture docs it took out of the inbox (issue #15).
pub const SEEDED_INBOX_FILE: &str = "seeded-inbox.json";
const SEEDED_INBOX_TMP: &str = "seeded-inbox.json.tmp";
const ASSETS_DIR: &str = "assets";

/// Why a store operation failed. The protocol maps each variant to a wire error code.
#[derive(Debug, Error)]
pub enum StoreError {
    /// The request is malformed or leaves the state invalid. The text alone: the wire's
    /// `invalid` code already says what it is, and several reasons go one per line.
    #[error("{0}")]
    Invalid(String),
    /// An inbox doc or an asset with this id exists with other content.
    #[error("this id already exists with other content")]
    Exists,
    /// The inbox doc is already done, so it can no longer be withdrawn; or an inbox doc
    /// attaches the asset, so it can not be deleted.
    #[error("taken: Jarvis has the inbox doc, or an inbox doc attaches the asset")]
    Taken,
    /// There is no such inbox doc or asset.
    #[error("not found")]
    NotFound,
    /// The file is over the 20 MiB limit.
    #[error("the file is over 20 MiB")]
    TooLarge,
    /// The store file is corrupt or of another schema, or a listed asset's file cannot be
    /// read; the file is left as it is.
    #[error("the store file is unreadable: {}: {reason}", .path.display())]
    Unreadable {
        /// The file.
        path: PathBuf,
        /// Why it cannot be read, for people and logs.
        reason: String,
    },
    /// Any other I/O error.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// What an asset needs besides its bytes; it is also the `asset.put` frame's `asset` field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct AssetMeta {
    /// The id the bytes are stored under.
    pub id: AssetId,
    /// The file name the user chose; any Unicode.
    pub name: String,
    /// The media type.
    pub content_type: String,
}

/// A stored asset, as `store.json` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetRecord {
    /// The id the bytes are stored under.
    pub id: AssetId,
    /// The file name the user chose.
    pub name: String,
    /// The media type.
    pub content_type: String,
    /// The size of the bytes.
    pub size_bytes: u64,
    /// When the bytes were stored (epoch ms, the store's clock): [`Store::collect_assets`] keeps
    /// an asset younger than [`ASSET_MIN_AGE`], which a doc or a Question may not name yet. An
    /// asset stored before this field has none and counts as old.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stored_at: Option<u64>,
}

/// How old an asset is before [`Store::collect_assets`] may delete it: one hour. A screenshot a
/// Worker reads is named by a card a moment later, and a file the HUD sent waits for the doc that
/// attaches it.
pub const ASSET_MIN_AGE: Duration = Duration::from_hours(1);

/// The result of a commit: the `rev` it produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Commit {
    /// The store's `rev` after the commit.
    pub rev: u64,
}

/// The state a snapshot frame carries.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// The store's `rev`.
    pub rev: u64,
    /// The `hud/state` doc.
    pub state: HudState,
    /// The inbox slice, not the whole inbox.
    pub inbox: BTreeMap<InboxId, InboxDoc>,
    /// The hosts, in the user's order.
    pub hosts: HostList,
    /// The gateway's settings and paired devices, their token hashes too: `to_wire` shows
    /// none of them.
    pub gateway: Gateway,
    /// Each batch's counts (Ruling R15) and the reports (board 6.3), derived from the state and
    /// the whole inbox (`batch_report`): the slice keeps no answer to a Question gone since.
    pub batches: BatchFacts,
}

/// What a snapshot derives of each batch from the state and the whole inbox.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BatchFacts {
    /// Each batch's counts, by its id.
    pub counts: BTreeMap<BatchId, BatchCounts>,
    /// The report of each done batch and of each batch all done for now.
    pub reports: BTreeMap<BatchId, BatchReport>,
    /// The newest round of each Reviews batch that had a Start.
    pub rounds: BTreeMap<BatchId, ReviewRound>,
}

impl BatchFacts {
    /// The facts of `state`'s batches, the decisions read from `inbox`, the whole inbox.
    #[must_use]
    pub fn of(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Self {
        Self {
            counts: state
                .workspace
                .batches
                .keys()
                .map(|id| (id.clone(), batch_report::counts(state, inbox, id)))
                .collect(),
            reports: batch_report::reports(state, inbox),
            rounds: state
                .workspace
                .batches
                .keys()
                .filter_map(|id| Some((id.clone(), review_round_of(state, inbox, id)?)))
                .collect(),
        }
    }
}

/// What a release engine's start did to a store ([`Store::set_aside_seeded`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetAside {
    /// The fixture docs it took out of the inbox, in id order.
    pub docs: Vec<InboxId>,
    /// Whether it asked the test data card.
    pub asked: bool,
}

/// What `store.json` holds.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoreFile {
    schema: u32,
    rev: u64,
    hud: HudState,
    #[serde(deserialize_with = "stored_inbox")]
    inbox: BTreeMap<InboxId, InboxDoc>,
    assets: BTreeMap<AssetId, AssetRecord>,
    /// The hosts, in the user's order.
    hosts: HostList,
    /// The gateway's settings and paired devices.
    gateway: Gateway,
}

impl StoreFile {
    fn empty() -> Self {
        Self {
            schema: SCHEMA,
            rev: 0,
            hud: HudState::default(),
            inbox: BTreeMap::new(),
            assets: BTreeMap::new(),
            hosts: first_start_hosts(),
            gateway: Gateway::default(),
        }
    }
}

/// The hosts of a first start: the `local` host with the usual clone folders of this user's
/// home that exist (none without a home).
fn first_start_hosts() -> HostList {
    let roots = std::env::home_dir()
        .map(|home| default_roots(&home))
        .unwrap_or_default();
    HostList::first_start(roots)
}

/// The store of one data folder.
pub struct Store {
    dir: PathBuf,
    clock: Arc<dyn Clock>,
    data: StoreFile,
    /// Test only: while set, [`Store::pair_device`] fails as a full disk would.
    #[cfg(test)]
    pair_fails: Arc<std::sync::atomic::AtomicBool>,
}

impl Store {
    /// Opens the store in `dir`, creating the folder when it is missing.
    ///
    /// A folder without `store.json` starts at rev 0 with an empty state. A stale
    /// `store.json.tmp` (a commit that did not finish) is removed; the previous `store.json`
    /// stays the truth.
    ///
    /// # Errors
    /// [`StoreError::Unreadable`] when `store.json` does not
    /// parse or has another schema, in which case no file is touched; [`StoreError::Io`].
    pub fn open(dir: &Path, clock: Arc<dyn Clock>) -> Result<Self, StoreError> {
        fs::create_dir_all(dir)?;
        let path = dir.join(STORE_FILE);
        let data = match fs::read(&path) {
            Ok(bytes) => parse(&bytes, &clock.now()).map_err(|reason| StoreError::Unreadable {
                path: path.clone(),
                reason,
            })?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => StoreFile::empty(),
            Err(error) => return Err(error.into()),
        };
        file::remove_stale(&dir.join(STORE_TMP))?;
        file::remove_stale_asset_tmps(&dir.join(ASSETS_DIR))?;
        Ok(Self {
            dir: dir.to_owned(),
            clock,
            data,
            #[cfg(test)]
            pair_fails: Arc::default(),
        })
    }

    /// Writes `fixture` into `dir` as rev 1, replacing any store there, and opens it with
    /// the clock stopped at the fixture's `now`.
    ///
    /// # Errors
    /// [`StoreError::Invalid`] when two inbox entries share an id or [`InboxDoc::validate`]
    /// refuses one; [`StoreError::Io`].
    pub fn seed(dir: &Path, fixture: Fixture) -> Result<Self, StoreError> {
        fs::create_dir_all(dir)?;
        let mut inbox = BTreeMap::new();
        for entry in fixture.inbox {
            entry
                .doc
                .validate()
                .map_err(|error| StoreError::Invalid(format!("inbox doc {}: {error}", entry.id)))?;
            if inbox.insert(entry.id.clone(), entry.doc).is_some() {
                return Err(StoreError::Invalid(format!(
                    "the fixture repeats the inbox id {}",
                    entry.id
                )));
            }
        }
        let mut hud = fixture.hud;
        // Issue #15: what the seed wrote is marked, so a release engine knows it for test data.
        hud.seeded = Some(seeded::SeededMark::of(&hud, inbox.keys()));
        let data = StoreFile {
            schema: SCHEMA,
            rev: 1,
            hud,
            inbox,
            assets: BTreeMap::new(),
            hosts: first_start_hosts(),
            gateway: Gateway::default(),
        };
        let store = Self {
            dir: dir.to_owned(),
            clock: Arc::new(FixedClock(fixture.now)),
            data,
            #[cfg(test)]
            pair_fails: Arc::default(),
        };
        store.persist(&store.data)?;
        file::remove_stale_asset_tmps(&dir.join(ASSETS_DIR))?;
        Ok(store)
    }

    /// A release engine's start on this store (issue #15, `domain::seeded`): each fixture doc
    /// out of the inbox, kept in `seeded-inbox.json` beside the store, and the test data card
    /// asked while the seed's data is there, in one commit; nothing, and no commit, on a store
    /// no seed wrote. The file is written before the commit, so a commit that fails leaves the
    /// docs in the inbox and the file holds them once more at the next start.
    ///
    /// # Errors
    /// [`StoreError::Io`].
    pub fn set_aside_seeded(&mut self) -> Result<SetAside, StoreError> {
        let start = seeded::at_release_start(&self.data.hud, &self.data.inbox, &self.now());
        if start.is_empty() {
            return Ok(SetAside::default());
        }
        if !start.set_aside.is_empty() {
            let path = self.dir.join(SEEDED_INBOX_FILE);
            // Docs a start before set aside (a commit that failed after its file) stay in it.
            let mut kept: BTreeMap<InboxId, Value> = fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default();
            for (id, doc) in &start.set_aside {
                kept.insert(
                    id.clone(),
                    serde_json::to_value(doc).map_err(io::Error::from)?,
                );
            }
            let bytes = serde_json::to_vec_pretty(&kept).map_err(io::Error::from)?;
            write_durably(&path, &self.dir.join(SEEDED_INBOX_TMP), &bytes)?;
        }
        let asked = start.asked;
        let docs: Vec<InboxId> = start.set_aside.keys().cloned().collect();
        self.commit(|data| {
            for id in &docs {
                data.inbox.remove(id);
            }
            if let Some(state) = start.state {
                data.hud = state;
            }
        })?;
        Ok(SetAside { docs, asked })
    }

    /// The `rev` of the last commit.
    #[must_use]
    pub fn rev(&self) -> u64 {
        self.data.rev
    }

    /// The current instant, by the store's clock.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        self.clock.now()
    }

    /// The state a snapshot frame carries, with the inbox cut to its slice.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            rev: self.data.rev,
            state: self.data.hud.clone(),
            inbox: inbox_slice(&self.data.hud, &self.data.inbox),
            hosts: self.data.hosts.clone(),
            gateway: self.data.gateway.clone(),
            batches: BatchFacts::of(&self.data.hud, &self.data.inbox),
        }
    }

    /// The `hud/state` doc.
    #[must_use]
    pub fn state(&self) -> &HudState {
        &self.data.hud
    }

    /// The whole inbox, every doc ever written; a snapshot carries only its slice.
    #[must_use]
    pub(crate) fn inbox(&self) -> &BTreeMap<InboxId, InboxDoc> {
        &self.data.inbox
    }

    /// Commits what a Run's rule decided, in one commit: the new HUD state, if any, and each
    /// inbox doc Jarvis took or noted, then each doc it drops (a closed batch's Remove, issue
    /// #14) deleted. A doc the patch does not name stays as it is.
    ///
    /// Once the commit landed, the patch's routing lines go to the routing log
    /// ([`routing_log`]), each at its rule's instant; an append that fails is logged and
    /// changes nothing. A commit that fails logs no line. A patch with no state change and no
    /// inbox doc has no rev and no snapshot (the current `rev`, no write): its work is still
    /// the actor's to tell, and its routing lines are still appended.
    ///
    /// # Errors
    /// [`StoreError::Io`].
    pub fn commit_patch(&mut self, patch: Patch) -> Result<Commit, StoreError> {
        let archived = self.archive_first(&patch);
        let commit = if patch.state.is_none()
            && patch.inbox.is_empty()
            && patch.dropped.is_empty()
            && archived.is_empty()
        {
            self.current()
        } else {
            self.commit(|data| {
                if let Some(state) = patch.state {
                    data.hud = state;
                }
                data.inbox.extend(patch.inbox);
                // A closed batch's Remove (issue #14): its docs leave the inbox.
                data.inbox.retain(|id, _| !patch.dropped.contains(id));
                // The work whose archive line is written leaves the state in this commit.
                let gone = domain_archive::take_out(&mut data.hud, &data.inbox, &archived);
                data.inbox.retain(|id, _| !gone.contains(id));
            })?
        };
        if let Err(error) = routing_log::append(&self.dir, &patch.events) {
            tracing::warn!(
                file = %self.dir.join(routing_log::ROUTING_LOG).display(),
                %error,
                "the routing log could not be appended; the commit stands"
            );
        }
        Ok(commit)
    }

    /// Writes the archive line of each part of `patch.archive` (bounded resources, Task 5), on
    /// the state and inbox the commit is about to make, and returns what its lines hold: the
    /// work the commit takes out of the state. A line comes first, as an asset's bytes do
    /// ([`Store::put_asset`]): a crash before the commit leaves the work in both files. A line
    /// that cannot be written is a `warn!` on stderr and its work stays in the state, for the
    /// next Board commit to name again.
    fn archive_first(&self, patch: &Patch) -> Due {
        let mut written = Due::default();
        if patch.archive.is_empty() {
            return written;
        }
        let state = patch.state.as_ref().unwrap_or(&self.data.hud);
        let mut inbox = self.data.inbox.clone();
        inbox.extend(patch.inbox.clone());
        inbox.retain(|id, _| !patch.dropped.contains(id));
        for entry in domain_archive::entries(state, &inbox, &patch.archive) {
            let batch = entry.batch.as_ref().map(|(batch, report)| (batch, report));
            match archive::append(&self.dir, batch, &entry.items) {
                Ok(()) => written.extend(entry.due()),
                Err(error) => tracing::warn!(
                    file = %self.dir.join(archive::ARCHIVE_DIR).display(),
                    %error,
                    "the archive could not be written; the work stays in the state"
                ),
            }
        }
        written
    }

    /// The hosts, in the user's order.
    #[must_use]
    pub fn hosts(&self) -> &HostList {
        &self.data.hosts
    }

    /// Replaces the host list, in one commit; the same list again commits too.
    ///
    /// # Errors
    /// [`StoreError::Io`].
    pub fn set_hosts(&mut self, hosts: HostList) -> Result<Commit, StoreError> {
        self.set_hosts_with(hosts, Vec::new())
    }

    /// Replaces the host list and adds `docs` (taken ones Jarvis writes, user-flow P5 D10: each
    /// Tie without the machines the list removes), in one commit.
    ///
    /// # Errors
    /// [`StoreError::Io`].
    pub fn set_hosts_with(
        &mut self,
        hosts: HostList,
        docs: Vec<(InboxId, InboxDoc)>,
    ) -> Result<Commit, StoreError> {
        self.commit(|data| {
            data.hosts = hosts;
            data.inbox.extend(docs);
        })
    }

    /// The gateway's settings and paired devices.
    #[must_use]
    pub fn gateway(&self) -> &Gateway {
        &self.data.gateway
    }

    /// The data folder this store lives in.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Replaces the gateway's settings, and "pair by itself" when `pair_by_itself` is some, in
    /// one commit; the same settings again commit too. Settings on mark the store
    /// (`Gateway::ever_on`).
    ///
    /// # Errors
    /// [`StoreError::Io`].
    pub fn set_gateway(
        &mut self,
        settings: GatewaySettings,
        pair_by_itself: Option<bool>,
    ) -> Result<Commit, StoreError> {
        self.commit(|data| {
            data.gateway.settings = settings;
            data.gateway.ever_on |= settings.enabled;
            if let Some(on) = pair_by_itself {
                data.gateway.pair_by_itself = on;
            }
        })
    }

    /// Changes the gateway by `change`, a rule of [`Gateway`]'s (issue #10: the switch
    /// "Paired devices can change commands and instructions" with the settings, a remote
    /// change noted or kept), in one commit; none when `change` says it changed nothing.
    ///
    /// # Errors
    /// [`StoreError::Io`].
    pub fn change_gateway(
        &mut self,
        change: impl FnOnce(&mut Gateway) -> bool,
    ) -> Result<Option<Commit>, StoreError> {
        let mut gateway = self.data.gateway.clone();
        if !change(&mut gateway) {
            return Ok(None);
        }
        gateway.ever_on |= gateway.settings.enabled;
        self.commit(|data| data.gateway = gateway).map(Some)
    }

    /// Adds a paired device, in one commit.
    ///
    /// # Errors
    /// [`StoreError::Io`].
    pub fn pair_device(&mut self, device: Device) -> Result<Commit, StoreError> {
        #[cfg(test)]
        if self.pair_fails.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(io::Error::other("the test fails the pairing's commit").into());
        }
        self.commit(|data| data.gateway.devices.push(device))
    }

    /// Test only: the switch that makes [`Store::pair_device`] fail while it is set.
    #[cfg(test)]
    pub(crate) fn pair_fails(&self) -> Arc<std::sync::atomic::AtomicBool> {
        Arc::clone(&self.pair_fails)
    }

    /// Forgets device `id` and its token hash, in one commit.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] when no device has that id; [`StoreError::Io`].
    pub fn revoke_device(&mut self, id: &DeviceId) -> Result<Commit, StoreError> {
        let mut gateway = self.data.gateway.clone();
        if !gateway.revoke(id) {
            return Err(StoreError::NotFound);
        }
        self.commit(|data| data.gateway = gateway)
    }

    /// Notes that device `id` was seen at `now`: a commit only when its stored `lastSeenAt`
    /// is over a minute old ([`Gateway::seen`], Ruling RB-4), else none.
    ///
    /// # Errors
    /// [`StoreError::Io`].
    pub fn device_seen(
        &mut self,
        id: &DeviceId,
        now: &Timestamp,
    ) -> Result<Option<Commit>, StoreError> {
        let mut gateway = self.data.gateway.clone();
        if !gateway.seen(id, now) {
            return Ok(None);
        }
        self.commit(|data| data.gateway = gateway).map(Some)
    }

    /// Raises `rev` by one without writing: a live fact (a host's state, GitHub's) changed,
    /// and the HUD takes only a snapshot whose `rev` rose. The file keeps its `rev` until the
    /// next commit, which writes the raised one plus one. A restart may so start below the
    /// last published `rev`; it is a new engine generation, whose `rev` the HUD does not
    /// compare with the old one.
    pub fn advance(&mut self) -> Commit {
        self.data.rev += 1;
        self.current()
    }

    /// Adds an inbox doc. The same id with the same submission (see
    /// [`InboxDoc::same_submission`]) is an earlier send again, even when Jarvis has taken
    /// the doc since: it changes nothing and answers with the current `rev`.
    ///
    /// # Errors
    /// [`StoreError::Invalid`] when [`InboxDoc::validate`] refuses the doc;
    /// [`StoreError::Exists`] for the same id with another submission; [`StoreError::Io`].
    pub fn add_inbox(&mut self, id: InboxId, doc: InboxDoc) -> Result<Commit, StoreError> {
        doc.validate()
            .map_err(|error| StoreError::Invalid(error.to_string()))?;
        if let Some(reasons) = crate::domain::flow::refusal(&self.data.hud, &doc, &self.data.inbox)
        {
            return Err(StoreError::Invalid(reasons));
        }
        match self.data.inbox.get(&id) {
            Some(existing) if existing.same_submission(&doc) => Ok(self.current()),
            Some(_) => Err(StoreError::Exists),
            None => self.commit(|data| {
                data.inbox.insert(id, doc);
            }),
        }
    }

    /// Withdraws an inbox doc that Jarvis has not taken.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] without such a doc; [`StoreError::Taken`] when
    /// [`InboxDoc::may_withdraw`] says no; [`StoreError::Io`].
    pub fn withdraw(&mut self, id: &InboxId) -> Result<Commit, StoreError> {
        let doc = self.data.inbox.get(id).ok_or(StoreError::NotFound)?;
        if !doc.may_withdraw() {
            return Err(StoreError::Taken);
        }
        self.commit(|data| {
            data.inbox.remove(id);
        })
    }

    /// Stores an attachment's bytes and lists it, in one commit. The bytes are written
    /// before the listing, so a listing never names missing bytes.
    ///
    /// An id is written once: the same name, media type and bytes again is an earlier send
    /// again, which changes nothing and answers with the listed record and the current `rev`.
    ///
    /// # Errors
    /// [`StoreError::TooLarge`] over 20 MiB; [`StoreError::Exists`] for a listed id with
    /// another name, media type or bytes (the stored bytes stay); [`StoreError::Unreadable`]
    /// when the id is listed but its file cannot be read; [`StoreError::Io`].
    pub fn put_asset(
        &mut self,
        meta: AssetMeta,
        bytes: &[u8],
    ) -> Result<(AssetRecord, Commit), StoreError> {
        if bytes.len() > MAX_ASSET_BYTES {
            return Err(StoreError::TooLarge);
        }
        let assets_dir = self.dir.join(ASSETS_DIR);
        if let Some(listed) = self.data.assets.get(&meta.id) {
            let same_meta = listed.name == meta.name
                && listed.content_type == meta.content_type
                && listed.size_bytes == bytes.len() as u64;
            if same_meta && read_listed(&assets_dir.join(meta.id.as_str()))? == bytes {
                return Ok((listed.clone(), self.current()));
            }
            return Err(StoreError::Exists);
        }
        fs::create_dir_all(&assets_dir)?;
        write_durably(
            &assets_dir.join(meta.id.as_str()),
            &file::asset_tmp(&assets_dir, meta.id.as_str()),
            bytes,
        )?;
        let record = AssetRecord {
            id: meta.id,
            name: meta.name,
            content_type: meta.content_type,
            size_bytes: bytes.len() as u64,
            stored_at: u64::try_from(self.clock.now().epoch_millis()).ok(),
        };
        let listed = record.clone();
        let commit = self.commit(|data| {
            data.assets.insert(listed.id.clone(), listed);
        })?;
        Ok((record, commit))
    }

    /// Reads an attachment: its media type and bytes.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] for an id that is not listed; [`StoreError::Unreadable`] when
    /// it is listed but its file is missing; [`StoreError::Io`].
    pub fn get_asset(&self, id: &AssetId) -> Result<(String, Vec<u8>), StoreError> {
        let record = self.data.assets.get(id).ok_or(StoreError::NotFound)?;
        let bytes = read_listed(&self.dir.join(ASSETS_DIR).join(id.as_str()))?;
        Ok((record.content_type.clone(), bytes))
    }

    /// Deletes an attachment that no inbox doc attaches. The flag says whether there was
    /// one; when there was none, nothing is committed and the commit is the current `rev`.
    ///
    /// The listing is committed first, then the file is removed: a failure of that last step
    /// leaves an orphan file, never a listing without bytes.
    ///
    /// # Errors
    /// [`StoreError::Taken`] when an inbox doc attaches it (see [`inbox_names_asset`]); the
    /// bytes stay. [`StoreError::Io`].
    pub fn delete_asset(&mut self, id: &AssetId) -> Result<(bool, Commit), StoreError> {
        if !self.data.assets.contains_key(id) {
            return Ok((false, self.current()));
        }
        if inbox_names_asset(&self.data.inbox, id) {
            return Err(StoreError::Taken);
        }
        let commit = self.commit(|data| {
            data.assets.remove(id);
        })?;
        file::remove_stale(&self.dir.join(ASSETS_DIR).join(id.as_str()))?;
        Ok((true, commit))
    }

    /// Deletes each asset that no inbox doc and no Question names ([`inbox_names_asset`],
    /// `Question::names_asset`) and that is older than [`ASSET_MIN_AGE`] at `now` (an asset with
    /// no `stored_at` is old). One commit takes the listings out; the files go after it, as in
    /// [`Self::delete_asset`]: a file that does not go is logged and left, never a listing
    /// without bytes. Returns how many assets went; none commits nothing (the commit is the
    /// current `rev`).
    ///
    /// # Errors
    /// [`StoreError::Io`] or the store file's write error from the commit; no asset goes then.
    pub fn collect_assets(&mut self, now: &Timestamp) -> Result<(u32, Commit), StoreError> {
        let cutoff = u64::try_from(now.epoch_millis())
            .unwrap_or_default()
            .saturating_sub(u64::try_from(ASSET_MIN_AGE.as_millis()).unwrap_or(u64::MAX));
        let unused: Vec<AssetId> = self
            .data
            .assets
            .values()
            .filter(|asset| asset.stored_at.is_none_or(|at| at <= cutoff))
            .map(|asset| asset.id.clone())
            .filter(|id| {
                !inbox_names_asset(&self.data.inbox, id)
                    && !self
                        .data
                        .hud
                        .questions
                        .values()
                        .any(|question| question.names_asset(id))
            })
            .collect();
        if unused.is_empty() {
            return Ok((0, self.current()));
        }
        let commit = self.commit(|data| {
            for id in &unused {
                data.assets.remove(id);
            }
        })?;
        let assets_dir = self.dir.join(ASSETS_DIR);
        for id in &unused {
            if let Err(error) = file::remove_stale(&assets_dir.join(id.as_str())) {
                tracing::warn!(asset = %id, %error, "an unused asset's file was not removed");
            }
        }
        Ok((u32::try_from(unused.len()).unwrap_or(u32::MAX), commit))
    }

    /// Merges `patch` into the HUD state (dev frames and tests): objects merge key by key,
    /// arrays and scalars replace. Returns the ids of the Questions the patch added.
    ///
    /// # Errors
    /// [`StoreError::Invalid`] when the merged result is not a valid state; the store is
    /// then unchanged. [`StoreError::Io`].
    pub fn apply_patch(&mut self, patch: &Value) -> Result<(Vec<QuestionId>, Commit), StoreError> {
        let mut merged = serde_json::to_value(&self.data.hud).map_err(|error| invalid(&error))?;
        merge(&mut merged, patch);
        let mut next: HudState = serde_json::from_value(merged).map_err(|error| invalid(&error))?;
        // A `Value` sorts its keys, and the Items' order is the plan's and the dispatch's: an
        // Item keeps its place, a new one goes last.
        let order = &self.data.hud.items;
        next.items
            .sort_by_cached_key(|id, _| order.get_index_of(id).unwrap_or(usize::MAX));
        let added = next
            .questions
            .keys()
            .filter(|id| !self.data.hud.questions.contains_key(*id))
            .cloned()
            .collect();
        let commit = self.commit(|data| data.hud = next)?;
        Ok((added, commit))
    }

    /// The commit that says "nothing changed": the current `rev`.
    fn current(&self) -> Commit {
        Commit { rev: self.data.rev }
    }

    /// Applies `change` to a copy, writes the copy with `rev + 1`, and only then keeps it,
    /// so a write that fails before the rename leaves the store as it was. A write that
    /// fails after the rename (the folder flush) still counts: the file is the truth, and
    /// the store keeps what the file holds.
    fn commit(&mut self, change: impl FnOnce(&mut StoreFile)) -> Result<Commit, StoreError> {
        let mut next = self.data.clone();
        change(&mut next);
        next.rev += 1;
        self.persist(&next)?;
        let commit = Commit { rev: next.rev };
        self.data = next;
        Ok(commit)
    }

    fn persist(&self, data: &StoreFile) -> Result<(), StoreError> {
        let bytes = serde_json::to_vec(data).map_err(io::Error::from)?;
        write_durably(
            &self.dir.join(STORE_FILE),
            &self.dir.join(STORE_TMP),
            &bytes,
        )?;
        Ok(())
    }
}

/// [`file::write_atomic`], with a failed folder flush logged: the file is replaced by then.
fn write_durably(target: &Path, tmp: &Path, bytes: &[u8]) -> io::Result<()> {
    if let file::Written::FolderSyncFailed(error) = file::write_atomic(target, tmp, bytes)? {
        tracing::warn!(
            file = %target.display(),
            %error,
            "the file was replaced but its folder could not be flushed"
        );
    }
    Ok(())
}

fn invalid(error: &serde_json::Error) -> StoreError {
    StoreError::Invalid(error.to_string())
}

/// The bytes of a listed asset; a missing file is [`StoreError::Unreadable`].
fn read_listed(path: &Path) -> Result<Vec<u8>, StoreError> {
    match fs::read(path) {
        Ok(bytes) => Ok(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(StoreError::Unreadable {
            path: path.to_owned(),
            reason: error.to_string(),
        }),
        Err(error) => Err(error.into()),
    }
}

/// The store file, when it parses and is of this schema or an older one; else why not. An
/// older file becomes this schema in memory ([`migrated`]); the file is left as it is until
/// the next commit.
///
/// A file of this schema is read once, typed, from its bytes (`file::decode`, Ruling T12):
/// not through a `Value`, whose objects sort their keys, as the Items keep the order they
/// were committed in (dispatch order). An older file goes through the `Value` its migration
/// edits, and takes the order back from its bytes ([`restore_item_order`]). An Item `history` key that is not milliseconds is skipped by the domain (Ruling 48), which counts it in the same read
/// (`History::skipped`); the count is logged here, since the domain does not log.
fn parse(bytes: &[u8], now: &Timestamp) -> Result<StoreFile, String> {
    let mut data = match file::decode(bytes, |data: &StoreFile| data.schema == SCHEMA)? {
        file::Decoded::Current(data) => data,
        file::Decoded::Other { value, typed } => {
            let mut data = migrated(value, typed, now)?;
            restore_item_order(&mut data.hud, bytes);
            data
        }
    };
    let skipped: usize = data
        .hud
        .items
        .values()
        .map(|item| item.history.skipped())
        .sum();
    if skipped > 0 {
        tracing::warn!(
            skipped,
            "Item history keys that are not milliseconds were skipped"
        );
    }
    let unread = unread_tiers(bytes);
    let mut items = 0_usize;
    for (id, item) in &mut data.hud.items {
        if unread.contains(id.as_str()) {
            item.forget_rating();
            items += 1;
        }
    }
    if items > 0 {
        tracing::warn!(
            items,
            "Items whose stored Tier word or signals this build does not read lost their Tier \
             and rating: each is rated again, once no Worker of it is live"
        );
    }
    Ok(data)
}

/// Whether a stored value is a word of this build.
type Reads = fn(&Value) -> bool;

/// The `repoSettings` keys whose words a later build may add, and whether a value is a word of
/// this build: the ladder's steps, the rater's model class, effort and access rung (whole-branch
/// review M14).
const WORD_SETTINGS: [(&str, Reads); 5] = [
    ("workerFloor", |value| {
        LadderStep::deserialize(value).is_ok()
    }),
    ("workerCeiling", |value| {
        LadderStep::deserialize(value).is_ok()
    }),
    ("raterClass", |value| ModelClass::deserialize(value).is_ok()),
    ("raterEffort", |value| {
        RaterEffort::deserialize(value).is_ok()
    }),
    ("raterAccess", |value| {
        RaterAccess::deserialize(value).is_ok()
    }),
];

/// The stored inbox: each doc as [`InboxDoc`] reads it, but a `repoSettings` doc's word
/// ([`WORD_SETTINGS`]) that this build does not know (a later build's, or a hand edit) is left
/// out, so it reads as that setting's default (the lowest rung for the access): a stored doc
/// never makes the store unreadable (exit 4). A request naming one stays refused: this is the
/// store's read alone. Logged once per read.
fn stored_inbox<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<InboxId, InboxDoc>, D::Error> {
    let mut dropped = 0_usize;
    let mut inbox = BTreeMap::new();
    for (id, mut doc) in BTreeMap::<InboxId, Value>::deserialize(deserializer)? {
        if doc.get("kind").and_then(Value::as_str) == Some("repoSettings")
            && let Some(fields) = doc.as_object_mut()
        {
            for (key, reads) in WORD_SETTINGS {
                let unread = fields
                    .get(key)
                    .is_some_and(|word| !word.is_null() && !reads(word));
                if unread {
                    fields.remove(key);
                    dropped += 1;
                }
            }
        }
        let doc = InboxDoc::deserialize(doc).map_err(serde::de::Error::custom)?;
        inbox.insert(id, doc);
    }
    if dropped > 0 {
        tracing::warn!(
            dropped,
            "repoSettings words this build does not know read as their defaults"
        );
    }
    Ok(inbox)
}

/// The Items of `bytes` with a stored Tier word (their own `tier`, or their rating's) that is
/// neither a cell nor one of the words stored before the routing (Task 4a), or a rating whose
/// signals hold a word no signal takes (Task 4b, [`unread_rating`]): the domain reads each as
/// none, and the store drops the Item's Tier and rating both, so a Tier never stays without
/// its rating. Only those keys are read, so a file that got this far cannot refuse it; a file
/// this read does not take names none.
fn unread_tiers(bytes: &[u8]) -> BTreeSet<String> {
    #[derive(Deserialize)]
    struct File {
        hud: Hud,
    }
    #[derive(Deserialize)]
    struct Hud {
        items: BTreeMap<String, Stored>,
    }
    #[derive(Deserialize)]
    struct Stored {
        #[serde(default)]
        tier: Option<Value>,
        #[serde(default)]
        rating: Option<Value>,
    }
    let unread_tier = |word: Option<&Value>| {
        word.and_then(Value::as_str)
            .is_some_and(|word| word.parse::<Tier>().is_err())
    };
    serde_json::from_slice::<File>(bytes).map_or_else(
        |_| BTreeSet::new(),
        |file| {
            file.hud
                .items
                .into_iter()
                .filter(|(_, item)| {
                    unread_tier(item.tier.as_ref())
                        || item.rating.as_ref().is_some_and(unread_rating)
                })
                .map(|(id, _)| id)
                .collect()
        },
    )
}

/// The Items as `bytes` hold them: the order a migration's `Value` sorted away. Only the keys
/// are read, so a file that got this far cannot refuse the read for an Item it already took.
fn restore_item_order(hud: &mut HudState, bytes: &[u8]) {
    #[derive(Deserialize)]
    struct File {
        hud: Hud,
    }
    #[derive(Deserialize)]
    struct Hud {
        items: IndexMap<ItemId, IgnoredAny>,
    }
    if let Ok(file) = serde_json::from_slice::<File>(bytes) {
        hud.items
            .sort_by_cached_key(|id, _| file.hud.items.get_index_of(id));
    }
}

/// A store file the typed read did not take, as its `value`: an older file migrated step by
/// step, or why it does not read (`typed`, the typed read's error, for a file of this schema).
fn migrated(mut value: Value, typed: Option<String>, now: &Timestamp) -> Result<StoreFile, String> {
    let schema = value.get("schema").and_then(Value::as_u64);
    let before_p2 = schema.is_some_and(|schema| schema < u64::from(SCHEMA_WITH_RUN));
    match schema {
        Some(schema) if schema == u64::from(SCHEMA) => {
            return Err(typed.unwrap_or_else(|| "the store does not read".to_owned()));
        }
        Some(schema) if schema == u64::from(SCHEMA_BEFORE_REVIEWS) => {}
        Some(schema) if schema == u64::from(SCHEMA_BEFORE_RECORDS) => {}
        Some(schema) if schema == u64::from(SCHEMA_BEFORE_REMOTE_HUD) => {}
        Some(schema) if schema == u64::from(SCHEMA_BEFORE_FIRST_LAUNCH) => {}
        Some(schema) if schema == u64::from(SCHEMA_WITH_TRACKS) => {}
        Some(schema) if schema == u64::from(SCHEMA_WITH_RUN) => {}
        Some(schema) if schema == u64::from(SCHEMA_WITH_ATTACH) => {}
        Some(schema) if schema == u64::from(SCHEMA_WITH_PROFILES) => {
            value = migrate_profiles_out(value);
        }
        Some(schema) if schema == u64::from(SCHEMA_WITHOUT_SKILLS) => {
            migrate_skills(&mut value)?;
            value = migrate_profiles_out(value);
        }
        Some(schema) if schema == u64::from(SCHEMA_WITHOUT_GATEWAY) => {
            migrate_gateway(&mut value)?;
            migrate_skills(&mut value)?;
            value = migrate_profiles_out(value);
        }
        Some(schema) if schema == u64::from(SCHEMA_WITH_CHASE) => {
            drop_chase_commands(&mut value);
            migrate_gateway(&mut value)?;
            migrate_skills(&mut value)?;
            value = migrate_profiles_out(value);
        }
        Some(schema) if schema == u64::from(SCHEMA_WITHOUT_HOSTS) => {
            migrate_hosts(&mut value)?;
            drop_chase_commands(&mut value);
            migrate_gateway(&mut value)?;
            migrate_skills(&mut value)?;
            value = migrate_profiles_out(value);
        }
        Some(schema) => return Err(format!("schema {schema}, not {SCHEMA}")),
        None => return Err("no schema number".to_owned()),
    }
    if before_p2 {
        value = migrate_p2(value);
    }
    let before_p4 = schema.is_some_and(|schema| schema < u64::from(SCHEMA_BEFORE_FIRST_LAUNCH));
    let value = if schema.is_some_and(|schema| schema < u64::from(SCHEMA_WITH_TRACKS)) {
        migrate_p3(value)
    } else {
        value
    };
    let value = if before_p4 { migrate_p4(value) } else { value };
    let mut file = StoreFile::deserialize(&value).map_err(|error| error.to_string())?;
    if schema.is_some_and(|schema| schema < u64::from(SCHEMA_BEFORE_REMOTE_HUD)) {
        migrate_p5(&mut file, now);
    }
    migrate_p6(&mut file);
    migrate_records(&mut file);
    migrate_reviews(&mut file);
    if before_p4 {
        flows_after_p4(&mut file.hud, &file.inbox);
    }
    if before_p2 {
        let plans = plan_review::to_plan_cards(&mut file.hud, &file.inbox);
        tracing::info!(
            plans,
            "store.json of schema 6 read as schema 7: open doubt cards dropped, each plan not approved by the user is reviewed again for a Plan card"
        );
    }
    Ok(file)
}

/// `state` and the stored docs `inbox` (each as a schema 8 store held it) as this build opens
/// them: the rules' tests' way to run an Item through the schema 9 migration (Review Focus 1).
#[cfg(test)]
pub(crate) fn migrated_for_tests(
    state: &HudState,
    inbox: &BTreeMap<InboxId, Value>,
) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let store = serde_json::json!({"schema": SCHEMA_WITH_TRACKS, "rev": 1, "hud": state,
        "inbox": inbox, "assets": {}, "hosts": HostList::first_start(Vec::new()),
        "gateway": Gateway::default(), "skills": {}});
    let now = Timestamp::new("2026-11-27T10:00:00.000Z").unwrap();
    let file = migrated(store, None, &now).unwrap();
    (file.hud, file.inbox)
}

/// Schema 9 to 10 (user-flow P5, the plan's migration table), on the typed file: each host
/// reads `agents: true` (its serde default) and each Setup no `machines` row (the Tie `All`);
/// a workspace with any batch, any connected repository or more hosts than a first start's
/// one has passed setup at `now`, the migration's time (D1), so an existing user sees no first
/// launch; any other workspace shows it.
fn migrate_p5(file: &mut StoreFile, now: &Timestamp) {
    let hud = &mut file.hud;
    let used = !hud.workspace.batches.is_empty()
        || !hud.repos.is_empty()
        || file.hosts.as_slice().len() > 1;
    if used && hud.workspace.setup_passed.is_none() {
        hud.workspace.setup_passed = Some(now.clone());
    }
    tracing::info!(
        passed = used,
        "store.json read as schema 10: every machine may run agents, every repository runs on all machines"
    );
}

/// Schema 10 to 11 (user-flow P6, the plan's store migration), on the typed file: each paired
/// device reads `pairedBy: code` and the gateway `pairByItself` at
/// [`crate::domain::PAIR_BY_ITSELF_DEFAULT`] (their serde defaults), so every device keeps its
/// token and its name (Review Focus 5).
fn migrate_p6(file: &mut StoreFile) {
    tracing::info!(
        devices = file.gateway.devices.len(),
        pair_by_itself = file.gateway.pair_by_itself,
        "store.json read as schema 11: each paired device paired with a code"
    );
}

/// Schema 11 to 12 (bounded resources, Task 2), on the typed file: each session-log record
/// reads as it was, with no `madeAt`, `keptAt`, `branch` or `stages` (their serde defaults), so
/// every record keeps its item, name, sessions, job ids, clean-up time and machine. It sets
/// nothing: a record made before this build cannot say when it was made.
fn migrate_records(file: &mut StoreFile) {
    tracing::info!(
        records = file.hud.session_logs.len(),
        "store.json read as schema 12: each record of what Jarvis made kept as it was"
    );
}

/// Schema 12 to 13 (the Review desk, Task 3a), on the typed file: no Item of an older store is
/// a review item, so each reads with no `requestedReview` (its serde default) and changes
/// nothing. The stamp of [`SCHEMA`] moves here from [`migrate_records`], so the last step of
/// every path writes it.
fn migrate_reviews(file: &mut StoreFile) {
    file.schema = SCHEMA;
    tracing::info!(
        items = file.hud.items.len(),
        "store.json read as schema 13: no Item is a review item"
    );
}

/// The Question kinds an answer, a dismiss, an approval or a plan answer names.
const ANSWER_KINDS: [&str; 4] = ["answer", "dismiss", "approval", "planAnswer"];

/// Schema 7 to 8 (user-flow P3 Task 1), on the `Value`: the Run (`hud.run`) becomes the
/// workspace (`hud.workspace`), as the plan's migration table says.
///
/// - Every row keeps `repos`, `sessionLogs`, `hosts`, `gateway` and `skills`. The Run's
///   `questionIds` (every key, `run` too), `trusted`, `trusting` and `agent` (as `usage`) move
///   to the workspace; its caps, `ratingsUsed`, `startsUsed`, `lastWake`, `nextWake` and
///   `toggles` go (R20, R46: a Run started with Copilot off keeps no switch; its Items rated
///   after the upgrade follow the repository's Setup, whose Review step decides Copilot; a
///   store of this branch's schema 8 keeps a batch's or a `newBatch` doc's `toggles` until the
///   next write: the typed read drops them).
/// - No Run: an empty workspace. A `stopped` Run, or one with no `id` (an older store's):
///   no batch; its Items, its Questions (but a repository's own, with no Item and no `run`
///   id) and the docs that answer them are dropped (a stopped Run starts nothing again, F1);
///   an untaken Item command of one of its Items (a `retry`, a `skip`) is taken with
///   [`RUN_STOPPED`], so it never replays on a new batch's Item of the same id (final review M2).
/// - A `booting`, `waiting` or `working` Run: batch `run`, its source the scope, its name the
///   scope's label (the `start` doc's `maxWorkers` goes: a batch has no agents at once of its
///   own, issue #35), `booting` until its Board commit landed, then `open`. Its Items are its Items but the
///   request-born ones (`source: "hud"`), which become loose; its `run-<k>` Questions stay.
/// - An untaken `start` doc becomes a `newBatch` doc with the same id and source; a taken one,
///   and every `stop` command, is dropped.
/// - The `settings` docs lose their caps and `maxWorkers`; the newest one's `maxWorkers`
///   becomes each host's `agentsAtOnce`.
///
/// Total: a part of another shape is left for the typed read to judge.
fn migrate_p3(mut store: Value) -> Value {
    let Value::Object(fields) = &mut store else {
        return store;
    };
    let newest_workers = newest_max_workers(fields.get("inbox"));
    let run = fields
        .get_mut("hud")
        .and_then(Value::as_object_mut)
        .and_then(|hud| hud.remove("run"))
        .and_then(|run| match run {
            Value::Object(run) => Some(run),
            _ => None,
        });
    let live = run.as_ref().is_some_and(|run| {
        run.contains_key("id") && run.get("state").and_then(Value::as_str) != Some("stopped")
    });
    let mut workspace = serde_json::Map::new();
    let mut batches = serde_json::Map::new();
    if let Some(run) = &run {
        for (from, to) in [
            ("questionIds", "questionIds"),
            ("trusted", "trusted"),
            ("trusting", "trusting"),
            ("agent", "usage"),
        ] {
            if let Some(value) = run.get(from) {
                workspace.insert(to.to_owned(), value.clone());
            }
        }
        let new_items = migrated_new_items(run, fields.get("hud"), fields.get("inbox"));
        if live && let Some(batch) = migrated_batch(run, new_items) {
            batches.insert(BatchId::MIGRATED.to_owned(), batch);
            // Batch `run` counts as the first, so the next is `b2`.
            workspace.insert("batchIds".to_owned(), Value::from(1));
        }
    }
    workspace.insert("batches".to_owned(), Value::Object(batches));
    let mut dropped_questions: BTreeSet<String> = BTreeSet::new();
    let mut dropped_items: BTreeSet<String> = BTreeSet::new();
    if let Some(Value::Object(hud)) = fields.get_mut("hud") {
        // A state with no Run that holds a workspace already (a file written in this shape under
        // an older number) keeps it.
        if run.is_some() || !hud.contains_key("workspace") {
            hud.insert("workspace".to_owned(), Value::Object(workspace));
        }
        if run.is_some() && !live {
            let items: BTreeSet<String> = match hud.remove("items") {
                Some(Value::Object(items)) => items.into_iter().map(|(id, _)| id).collect(),
                _ => BTreeSet::new(),
            };
            hud.insert("items".to_owned(), Value::Object(serde_json::Map::new()));
            dropped_items.clone_from(&items);
            if let Some(Value::Object(questions)) = hud.get_mut("questions") {
                questions.retain(|id, question| {
                    let of_the_run = question
                        .get("item")
                        .and_then(Value::as_str)
                        .is_some_and(|item| items.contains(item))
                        || id.starts_with("run-");
                    if of_the_run {
                        dropped_questions.insert(id.clone());
                    }
                    !of_the_run
                });
            }
        } else if live && let Some(Value::Object(items)) = hud.get_mut("items") {
            for item in items.values_mut() {
                if let Value::Object(item) = item {
                    let loose = item.get("source").and_then(Value::as_str) == Some("hud");
                    let batch = if loose {
                        Value::Null
                    } else {
                        Value::from(BatchId::MIGRATED)
                    };
                    item.insert("batch".to_owned(), batch);
                }
            }
        }
    }
    if let Some(Value::Object(inbox)) = fields.get_mut("inbox") {
        migrated_inbox(inbox, &dropped_questions, &dropped_items);
    }
    if let (Some(workers), Some(Value::Array(hosts))) = (newest_workers, fields.get_mut("hosts")) {
        for host in hosts {
            if let Some(Value::Object(settings)) = host.get_mut("settings") {
                settings.insert("agentsAtOnce".to_owned(), Value::from(workers));
            }
        }
    }
    fields.insert("schema".to_owned(), Value::from(SCHEMA));
    tracing::info!(
        live,
        dropped_questions = dropped_questions.len(),
        "store.json of schema 7 read as schema 8: its run is the workspace's batch"
    );
    store
}

/// The note of an untaken Item command of a stopped Run's Item at the migration (final review
/// M2): taken with it, so it never replays on an Item of the same id in a new batch.
pub(crate) const RUN_STOPPED: &str = "its Run stopped before the upgrade: nothing to do";

/// The inbox of schema 7 as schema 8 reads it (see [`migrate_p3`]): the docs that answer a
/// dropped Question, every `stop` command and each taken `start` doc go; an untaken `start`
/// doc becomes a `newBatch` doc, an untaken Item command of a dropped Item (`dropped_items`) is
/// taken with [`RUN_STOPPED`] (its `at` as its `doneAt`), and the `settings` docs lose their caps
/// and `maxWorkers`.
fn migrated_inbox(
    inbox: &mut serde_json::Map<String, Value>,
    dropped_questions: &BTreeSet<String>,
    dropped_items: &BTreeSet<String>,
) {
    inbox.retain(|_, doc| {
        let kind = doc.get("kind").and_then(Value::as_str);
        let taken = doc.get("doneAt").is_some_and(|done| !done.is_null());
        let answers_a_dropped = kind.is_some_and(|kind| ANSWER_KINDS.contains(&kind))
            && doc
                .get("question")
                .and_then(Value::as_str)
                .is_some_and(|question| dropped_questions.contains(question));
        let stop =
            kind == Some("command") && doc.get("type").and_then(Value::as_str) == Some("stop");
        !(answers_a_dropped || stop || (kind == Some("start") && taken))
    });
    for doc in inbox.values_mut() {
        match doc.get("kind").and_then(Value::as_str) {
            Some("start") => *doc = new_batch_of_start(doc),
            Some("command") => {
                let untaken = doc.get("doneAt").is_none_or(Value::is_null);
                let of_a_dropped = doc
                    .get("item")
                    .and_then(Value::as_str)
                    .is_some_and(|item| dropped_items.contains(item));
                if untaken
                    && of_a_dropped
                    && let Value::Object(command) = doc
                {
                    let at = command.get("at").cloned().unwrap_or(Value::Null);
                    command.insert("doneAt".to_owned(), at);
                    command.insert("note".to_owned(), Value::from(RUN_STOPPED));
                }
            }
            Some("settings") => {
                if let Value::Object(settings) = doc {
                    for key in ["maxWorkers", "maxRatings", "maxStarts"] {
                        settings.remove(key);
                    }
                }
            }
            _ => {}
        }
    }
}

/// The live Run `run` as batch `run` (see [`migrate_p3`]); none when its scope does not read.
fn migrated_batch(run: &serde_json::Map<String, Value>, new_items: NewItems) -> Option<Value> {
    let source = Source::from(OldScope::deserialize(run.get("scope")?).ok()?);
    let iteration = run
        .get("iteration")
        .and_then(|iteration| Iteration::deserialize(iteration).ok());
    let boarded = run.get("boarded").and_then(Value::as_bool) == Some(true);
    let batch = Batch {
        id: BatchId::new(BatchId::MIGRATED).ok()?,
        name: source.label(),
        mark: source.mark(iteration.as_ref()),
        iteration,
        state: if boarded {
            BatchState::Open
        } else {
            BatchState::Booting
        },
        new_items,
        repos: run
            .get("repos")
            .and_then(|repos| BTreeSet::<String>::deserialize(repos).ok())
            .unwrap_or_default(),
        began_at: run.get("beganAt").and_then(Value::as_u64).unwrap_or(0),
        done_at: None,
        boarded,
        board_awaited: run.get("boardAwaited").and_then(Value::as_bool) == Some(true),
        board_error: run
            .get("boardError")
            .and_then(Value::as_str)
            .map(str::to_owned),
        elsewhere: std::collections::BTreeMap::new(),
        usage_marks: None,
        pace: crate::domain::rating_pace::RatePace::default(),
        status_options: Vec::new(),
        source,
    };
    serde_json::to_value(batch).ok()
}

/// The migrated batch's rule for new Items (§10 rule 1: nothing gets worse): `start` when every
/// repository of the Run (its `repos` and its Items') resolves the old repository setting
/// `newItems` to `auto` (the newest taken `repoSettings` doc of it, a whole layer over the
/// default `auto`), else `ask`, as the Run's later gates did.
fn migrated_new_items(
    run: &serde_json::Map<String, Value>,
    hud: Option<&Value>,
    inbox: Option<&Value>,
) -> NewItems {
    let mut repos: BTreeSet<String> = run
        .get("repos")
        .and_then(|repos| BTreeSet::<String>::deserialize(repos).ok())
        .unwrap_or_default();
    if let Some(Value::Object(items)) = hud.and_then(|hud| hud.get("items")) {
        repos.extend(
            items
                .values()
                .filter_map(|item| item.get("repo").and_then(Value::as_str))
                .map(str::to_owned),
        );
    }
    let docs: Vec<(&String, &Value)> = match inbox {
        Some(Value::Object(inbox)) => inbox
            .iter()
            .filter(|(_, doc)| doc.get("kind").and_then(Value::as_str) == Some("repoSettings"))
            .filter(|(_, doc)| doc.get("doneAt").and_then(Value::as_str).is_some())
            .collect(),
        _ => Vec::new(),
    };
    let auto = |repo: &String| {
        docs.iter()
            .filter(|(_, doc)| doc.get("repo").and_then(Value::as_str) == Some(repo.as_str()))
            .max_by_key(|(id, doc)| {
                (
                    doc.get("doneAt").and_then(Value::as_str),
                    doc.get("at").and_then(Value::as_str),
                    *id,
                )
            })
            .and_then(|(_, doc)| doc.get("newItems").and_then(Value::as_str))
            .is_none_or(|rule| rule == "auto")
    };
    if repos.iter().all(auto) {
        NewItems::Start
    } else {
        NewItems::Ask
    }
}

/// An untaken `start` doc as the `newBatch` doc of the same id (see [`migrate_p3`]); a scope
/// that does not read is left for the typed read to refuse.
fn new_batch_of_start(start: &Value) -> Value {
    let Some(source) = start
        .get("scope")
        .and_then(|scope| OldScope::deserialize(scope).ok())
        .map(Source::from)
        .and_then(|source| serde_json::to_value(source).ok())
    else {
        return start.clone();
    };
    let field = |key: &str| start.get(key).cloned().unwrap_or(Value::Null);
    serde_json::json!({
        "kind": "newBatch",
        "source": source,
        "name": null,
        "newItems": "ask",
        "at": field("at"),
        "doneAt": null,
        "note": null,
    })
}

/// The `maxWorkers` of the newest `settings` doc of `inbox` (by its `doneAt`, then its `at`,
/// then its id, as `InboxDoc::taking_order` orders them), if any.
fn newest_max_workers(inbox: Option<&Value>) -> Option<u8> {
    let Some(Value::Object(inbox)) = inbox else {
        return None;
    };
    inbox
        .iter()
        .filter(|(_, doc)| doc.get("kind").and_then(Value::as_str) == Some("settings"))
        .filter_map(|(id, doc)| {
            let workers = u8::try_from(doc.get("maxWorkers")?.as_u64()?).ok()?;
            let done = doc.get("doneAt").and_then(Value::as_str).map(str::to_owned);
            let at = doc.get("at").and_then(Value::as_str).map(str::to_owned);
            Some(((done.is_none(), done, at, id.clone()), workers))
        })
        .max_by(|(one, _), (other, _)| one.cmp(other))
        .map(|(_, workers)| workers)
        .filter(|workers| (1..=4).contains(workers))
}

/// Schema 6 to 7 (user-flow P2 Task 1), on the `Value`: the `attach` Questions go (their Items
/// keep their Worker; the next poll asks again in the new way), and each stored Setup layer
/// (a `repoSetup` doc's rows, a repository's proposal) loses its `copilot` row, which reads as
/// its `review` row ([`repo_setup::review_of_copilot`]); a setup card's `copilot` row and a
/// proposal's `copilot` source go with it. Total: a part of another shape is left for the typed
/// read to judge. The open doubt cards go after the typed read ([`migrated`]).
fn migrate_p2(mut store: Value) -> Value {
    let Value::Object(fields) = &mut store else {
        return store;
    };
    let mut attach = 0_usize;
    if let Some(hud) = fields.get_mut("hud") {
        if let Some(Value::Object(questions)) = hud.get_mut("questions") {
            let before = questions.len();
            questions.retain(|_, question| {
                question.get("kind").and_then(Value::as_str) != Some("attach")
            });
            attach = before - questions.len();
            for question in questions.values_mut() {
                if let Some(Value::Array(rows)) = question
                    .get_mut("setup")
                    .and_then(|card| card.get_mut("rows"))
                {
                    rows.retain(|row| row.get("name").and_then(Value::as_str) != Some("copilot"));
                }
            }
        }
        if let Some(Value::Object(repos)) = hud.get_mut("repos") {
            for entry in repos.values_mut() {
                if let Some(proposal) = entry.get_mut("proposal").filter(|p| p.is_object()) {
                    if let Some(setup) = proposal.get_mut("setup") {
                        fold_copilot(setup);
                    }
                    if let Some(Value::Object(sources)) = proposal.get_mut("sources") {
                        sources.remove("copilot");
                    }
                }
            }
        }
    }
    if let Some(Value::Object(inbox)) = fields.get_mut("inbox") {
        for doc in inbox.values_mut() {
            if doc.get("kind").and_then(Value::as_str) == Some("repoSetup")
                && let Some(rows) = doc.get_mut("rows")
            {
                fold_copilot(rows);
            }
        }
    }
    fields.insert("schema".to_owned(), Value::from(SCHEMA_WITH_RUN));
    tracing::info!(
        attach,
        "store.json of schema 6 read as schema 7, without its attach Questions"
    );
    store
}

/// A stored Setup layer's `copilot` row folded into its `review` row
/// ([`repo_setup::review_of_copilot`]); a layer that sets `review` already keeps it, and a word
/// this build does not read sets nothing.
fn fold_copilot(rows: &mut Value) {
    let Value::Object(rows) = rows else {
        return;
    };
    let Some(word) = rows.remove("copilot") else {
        return;
    };
    let review = CopilotRule::deserialize(&word)
        .ok()
        .and_then(repo_setup::review_of_copilot)
        .and_then(|review| serde_json::to_value(review).ok());
    if let Some(review) = review
        && rows.get("review").is_none_or(Value::is_null)
    {
        rows.insert("review".to_owned(), review);
    }
}

/// Schema 2 to 3: the `chase` command docs go (Ruling 3C-P9): the app does not chase reviewers,
/// and the typed read refuses the word. A file with no `inbox` object is left for that read to
/// refuse.
fn drop_chase_commands(store: &mut Value) {
    let dropped = store
        .get_mut("inbox")
        .and_then(Value::as_object_mut)
        .map_or(0, |inbox| {
            let before = inbox.len();
            inbox.retain(|_, doc| !is_chase_command(doc));
            before - inbox.len()
        });
    if let Value::Object(fields) = store {
        fields.insert("schema".to_owned(), Value::from(SCHEMA_WITHOUT_GATEWAY));
    }
    tracing::info!(
        dropped,
        "store.json of schema 2 read as schema 3, without its chase command docs"
    );
}

/// Schema 3 to 4: the gateway, off on its default port, with no paired device.
fn migrate_gateway(store: &mut Value) -> Result<(), String> {
    let Value::Object(fields) = store else {
        return Err("the store is not an object".to_owned());
    };
    let gateway = serde_json::to_value(Gateway::default()).map_err(|error| error.to_string())?;
    fields.insert("gateway".to_owned(), gateway);
    fields.insert("schema".to_owned(), Value::from(SCHEMA_WITHOUT_SKILLS));
    tracing::info!("store.json of schema 3 read as schema 4, with the gateway off");
    Ok(())
}

/// Schema 4 to 5: the bundled skills' overrides, none set.
fn migrate_skills(store: &mut Value) -> Result<(), String> {
    let Value::Object(fields) = store else {
        return Err("the store is not an object".to_owned());
    };
    fields.insert("skills".to_owned(), Value::Object(serde_json::Map::new()));
    fields.insert("schema".to_owned(), Value::from(SCHEMA_WITH_PROFILES));
    tracing::info!("store.json of schema 4 read as schema 5, with no skill override");
    Ok(())
}

/// Schema 5 to 6 (user-flow P1 Task 6): the workflow profiles go, and each repository is set
/// up again (its Setup card asks). The live Run keeps its repositories: `run.workflows`, each
/// repository to a Profile's name, becomes `run.repos`, its keys. Total: a store with no Run,
/// a Run with no `workflows` or `workflows` of another shape loses only what it cannot keep.
fn migrate_profiles_out(mut store: Value) -> Value {
    let Value::Object(fields) = &mut store else {
        return store;
    };
    let profiles = match fields.remove("profiles") {
        Some(Value::Array(profiles)) => profiles.len(),
        _ => 0,
    };
    if let Some(Value::Object(run)) = fields.get_mut("hud").and_then(|hud| hud.get_mut("run"))
        && let Some(workflows) = run.remove("workflows")
    {
        let repos: Vec<Value> = match workflows {
            Value::Object(workflows) => {
                workflows.into_iter().map(|(repo, _)| repo.into()).collect()
            }
            _ => Vec::new(),
        };
        run.insert("repos".to_owned(), Value::Array(repos));
    }
    fields.insert("schema".to_owned(), Value::from(SCHEMA_WITH_ATTACH));
    tracing::info!(
        profiles,
        "store.json of schema 5 read as schema 6, without its profiles: each repository is set up again"
    );
    store
}

fn is_chase_command(doc: &Value) -> bool {
    doc.get("kind").and_then(Value::as_str) == Some("command")
        && doc.get("type").and_then(Value::as_str) == Some("chase")
}

/// Schema 1 to 2: the first start's hosts, which phase 1a did not store.
fn migrate_hosts(store: &mut Value) -> Result<(), String> {
    let Value::Object(fields) = store else {
        return Err("the store is not an object".to_owned());
    };
    let hosts = serde_json::to_value(first_start_hosts()).map_err(|error| error.to_string())?;
    fields.insert("hosts".to_owned(), hosts);
    fields.insert("schema".to_owned(), Value::from(SCHEMA_WITH_CHASE));
    tracing::info!("store.json of schema 1 read as schema 2, with the local host");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;
    use std::sync::Arc;

    use serde_json::{Value, json};

    use super::{AssetMeta, Clock, Fixture, Store, SystemClock};
    use crate::domain::archive::Due;
    use crate::domain::carry::to_rate;
    use crate::domain::examples::item_id;
    use crate::domain::rules::Work;
    use crate::domain::{AssetId, InboxId, QuestionId, RepoName, Timestamp};

    /// A clock the test moves: epoch milliseconds.
    struct Moving(std::sync::atomic::AtomicI64);

    impl Moving {
        fn at(millis: i64) -> Arc<Self> {
            Arc::new(Self(millis.into()))
        }

        fn set(&self, millis: i64) {
            self.0.store(millis, std::sync::atomic::Ordering::SeqCst);
        }
    }

    impl Clock for Moving {
        fn now(&self) -> Timestamp {
            Timestamp::from_epoch_millis(self.0.load(std::sync::atomic::Ordering::SeqCst))
        }
    }

    const HOUR: i64 = 60 * 60 * 1000;
    const START: i64 = 1_800_000_000_000;

    fn meta(id: &str) -> AssetMeta {
        AssetMeta {
            id: AssetId::new(id).unwrap(),
            name: format!("{id}.png"),
            content_type: "image/png".to_owned(),
        }
    }

    /// An inbox request that attaches asset `id`.
    fn request_attaching(id: &str) -> crate::domain::InboxDoc {
        serde_json::from_value(json!({
            "kind": "request", "type": "text", "repo": null, "text": "see the file",
            "attachments": [{"id": id, "name": "x.png", "contentType": "image/png", "sizeBytes": 4}],
            "at": "2026-10-30T10:00:00.000Z", "doneAt": null, "note": null,
        }))
        .unwrap()
    }

    /// The sample `qa` Question; its automated run's screenshots are the assets it names.
    fn qa_question() -> Value {
        serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-qa-automated.json"
        ))
        .unwrap()
    }

    fn listed(store: &Store, id: &str) -> bool {
        store.data.assets.contains_key(&AssetId::new(id).unwrap())
    }

    /// A store in a new folder on a clock at [`START`], holding assets `a-doc`, `a-qa`,
    /// `a-free` and `qa-acme-demo-101-1-1793269860000-QA1.jpg`: the first attached by an inbox
    /// doc, the last named by the sample QA card.
    fn with_assets() -> (tempfile::TempDir, Store, Arc<Moving>) {
        let dir = tempfile::TempDir::new().unwrap();
        let clock = Moving::at(START);
        let mut store = Store::open(dir.path(), clock.clone()).unwrap();
        for id in [
            "a-doc",
            "a-free",
            "qa-acme-demo-101-1-1793269860000-QA1.jpg",
        ] {
            store.put_asset(meta(id), b"png").unwrap();
        }
        store
            .add_inbox(
                InboxId::new("1793353560000-request-a1").unwrap(),
                request_attaching("a-doc"),
            )
            .unwrap();
        store
            .apply_patch(&json!({"questions": {"1793269800000-qa-acme-demo-101": qa_question()}}))
            .unwrap();
        (dir, store, clock)
    }

    /// Bounded resources, Task 4: a doc's attachment and a Question's screenshot stay at any age;
    /// an asset that nothing names goes, its file with it.
    #[test]
    fn collect_assets_keeps_what_a_doc_or_a_question_names() {
        let (dir, mut store, clock) = with_assets();
        clock.set(START + 2 * HOUR);

        let (gone, _) = store.collect_assets(&clock.now()).unwrap();

        assert_eq!(gone, 1);
        assert!(!listed(&store, "a-free"));
        assert!(!dir.path().join("assets/a-free").exists());
        assert!(listed(&store, "a-doc"));
        assert!(dir.path().join("assets/a-doc").exists());
        let shot = "qa-acme-demo-101-1-1793269860000-QA1.jpg";
        assert!(listed(&store, shot));
        assert!(dir.path().join("assets").join(shot).exists());
        // The listing is committed: a store opened again lists the same.
        let rev = store.rev();
        let (again, commit) = store.collect_assets(&clock.now()).unwrap();
        assert_eq!(
            (again, commit.rev),
            (0, rev),
            "nothing more goes, no commit"
        );
        drop(store);
        let store = Store::open(dir.path(), Arc::new(SystemClock)).unwrap();
        assert!(!listed(&store, "a-free") && listed(&store, "a-doc"));
    }

    /// The state of a done batch `b1` (two Items) and a loose Item, all ended, over 30 days old at
    /// [`archive_clock`].
    fn archivable() -> crate::domain::HudState {
        use crate::domain::archive::examples::{done_batch, id, item, record};
        let mut state = done_batch();
        state.items.insert(id("acme-demo-3"), item(3, "done", None));
        state.session_logs.push(record("acme-demo-3", true));
        state
    }

    fn archive_patch(
        state: Option<crate::domain::HudState>,
        due: crate::domain::archive::Due,
    ) -> crate::domain::rules::Patch {
        crate::domain::rules::Patch {
            state,
            archive: due,
            ..Default::default()
        }
    }

    fn due_all() -> crate::domain::archive::Due {
        use crate::domain::archive::examples::{batch_id, id};
        crate::domain::archive::Due {
            batches: vec![batch_id()],
            items: vec![id("acme-demo-3")],
        }
    }

    /// Bounded resources, Task 5: a commit that names due work writes its archive lines first
    /// (the batch whole with its report, then the loose Item) and takes it out of the state in
    /// the same commit; the Item records stay, and the commit is one `rev`.
    #[test]
    fn a_commit_writes_the_archive_line_then_takes_the_work_out() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), Moving::at(START)).unwrap();
        store
            .commit_patch(archive_patch(Some(archivable()), Due::default()))
            .unwrap();
        let before = store.rev();
        assert_eq!(store.state().items.len(), 3);

        let commit = store.commit_patch(archive_patch(None, due_all())).unwrap();
        assert_eq!(commit.rev, before + 1);
        assert!(store.state().items.is_empty(), "{:?}", store.state().items);
        assert!(store.state().workspace.batches.is_empty());
        assert_eq!(store.state().session_logs.len(), 3, "the records stay");

        let text = std::fs::read_to_string(dir.path().join("archive/archive.jsonl")).unwrap();
        let lines: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(
            lines.len(),
            2,
            "one line for the batch, one for the loose Item"
        );
        assert_eq!(lines[0]["batch"]["id"], "b1");
        assert_eq!(lines[0]["report"]["batch"], "b1");
        assert_eq!(lines[0]["items"].as_array().unwrap().len(), 2);
        assert_eq!(lines[1]["batch"], Value::Null);
        assert_eq!(lines[1]["items"][0]["id"], "acme-demo-3");
        // The commit reached the disk: a new store reads the work gone.
        let reopened = Store::open(dir.path(), Moving::at(START)).unwrap();
        assert!(reopened.state().items.is_empty());
    }

    /// A line that cannot be written leaves the work in the state (and commits nothing for it):
    /// the next Board commit names it again.
    #[test]
    fn work_whose_archive_line_failed_stays_in_the_state() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), Moving::at(START)).unwrap();
        store
            .commit_patch(archive_patch(Some(archivable()), Due::default()))
            .unwrap();
        // A file where the archive's folder belongs.
        std::fs::write(dir.path().join("archive"), b"in the way").unwrap();
        let before = store.rev();

        let commit = store.commit_patch(archive_patch(None, due_all())).unwrap();
        assert_eq!(commit.rev, before, "nothing to commit");
        assert_eq!(store.state().items.len(), 3);
        assert_eq!(store.state().workspace.batches.len(), 1);
    }

    /// A screenshot read just now is named a moment later: an unnamed asset younger than an hour
    /// stays, and goes once it is older. An asset stored before `storedAt` existed is old.
    #[test]
    fn collect_assets_keeps_an_asset_younger_than_an_hour() {
        let (dir, mut store, clock) = with_assets();
        clock.set(START + HOUR - 1);
        assert_eq!(store.collect_assets(&clock.now()).unwrap().0, 0);
        assert!(listed(&store, "a-free"));

        clock.set(START + HOUR);
        assert_eq!(store.collect_assets(&clock.now()).unwrap().0, 1);
        assert!(!listed(&store, "a-free"));

        // A store from before `storedAt`: no field, so the asset counts as old.
        let mut saved: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join("store.json")).unwrap())
                .unwrap();
        saved["assets"]["a-old"] = json!(
            {"id": "a-old", "name": "o.png", "contentType": "image/png", "sizeBytes": 3}
        );
        std::fs::write(dir.path().join("assets/a-old"), b"old").unwrap();
        drop(store);
        std::fs::write(dir.path().join("store.json"), saved.to_string()).unwrap();
        let mut store = Store::open(dir.path(), clock.clone()).unwrap();
        assert_eq!(
            store.data.assets[&AssetId::new("a-old").unwrap()].stored_at,
            None
        );
        assert_eq!(store.collect_assets(&clock.now()).unwrap().0, 1);
        assert!(!listed(&store, "a-old"));
        assert!(!dir.path().join("assets/a-old").exists());
    }

    /// Task 4a review: a rating whose stored Tier word is no Tier, beside a valid Item Tier (a
    /// hand edit, a later build's word), drops both, so the `todo` Item is rated again: a Tier
    /// with no rating would start a Worker that fails "the Item is not rated" for ever.
    #[test]
    fn an_unknown_rating_word_beside_a_valid_item_tier_is_rated_again() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/working.json");
        let fixture: Fixture =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        drop(Store::seed(dir.path(), fixture).unwrap());
        let file = dir.path().join("store.json");
        let mut saved: Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let item = &mut saved["hud"]["items"]["acme-demo-102"];
        item["tier"] = json!("sonnet/high");
        item["rating"] = json!({
            "n": 102, "issueType": "Feature", "tier": "fable/max", "tierReason": "two files",
            "track": "standard", "trackReason": "the usual way", "copilot": false,
            "design": "none", "designRef": "", "tldr": "Done when it ships.", "links": [],
            "questions": [], "cherryPick": "", "dependsOn": [], "resumeBranch": ""
        });
        std::fs::write(&file, saved.to_string()).unwrap();

        let store = Store::open(dir.path(), Arc::new(SystemClock)).unwrap();

        let state = &store.snapshot().state;
        let item = &state.items[&item_id("acme-demo-102")];
        assert_eq!((item.tier, item.rating.as_ref()), (None, None));
        assert!(
            to_rate(state, &BTreeSet::new()).iter().any(
                |work| matches!(work, Work::Rate { item, .. } if *item == item_id("acme-demo-102"))
            ),
            "rated again"
        );
    }

    /// A real schema-5 `store.json` (seeded from `fixtures/working.json` by the build before
    /// user-flow P1 Task 6): two imported profiles, a live Run whose `workflows` names a
    /// Profile for acme/api and acme/demo, and acme-demo-101 with a live Worker.
    const SCHEMA_5: &str = include_str!("../../../fixtures/stores/schema-5-live-run.json");

    /// A data folder holding `store` as its `store.json`.
    fn folder_with(store: &Value) -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join("store.json"), store.to_string()).unwrap();
        dir
    }

    /// The `store.json` of `dir` after one commit.
    fn committed(dir: &Path) -> Value {
        let mut store = Store::open(dir, Arc::new(SystemClock)).unwrap();
        let settings = store.gateway().settings;
        store.set_gateway(settings, None).unwrap();
        serde_json::from_str(&std::fs::read_to_string(dir.join("store.json")).unwrap()).unwrap()
    }

    /// User-flow P1 Task 6: the profiles go with schema 6; each repository is set up again.
    #[test]
    fn a_schema_5_store_with_profiles_opens_without_them() {
        let old: Value = serde_json::from_str(SCHEMA_5).unwrap();
        let dir = folder_with(&old);

        let saved = committed(dir.path());

        assert_eq!(saved["schema"], 13);
        assert_eq!(saved.get("profiles"), None, "{saved}");
        assert_eq!(saved["hud"].get("run"), None);
        assert_eq!(saved["inbox"], old["inbox"], "the inbox is kept");
        let mut hosts = old["hosts"].clone();
        for host in hosts.as_array_mut().unwrap() {
            // Schema 8 writes each host's agents at once, the default with no settings doc.
            host["settings"]["agentsAtOnce"] = json!(2);
            // Schema 10 writes each host's "agents may run here", on.
            host["settings"]["agents"] = json!(true);
            // Bounded resources: a store without them reads builds at once Auto, model calls 4.
            host["settings"]["buildsAtOnce"] = Value::Null;
            host["settings"]["callsAtOnce"] = json!(4);
        }
        assert_eq!(saved["hosts"], hosts, "the hosts are kept");
    }

    /// Review Focus 4: the live Run keeps its id, its repositories (the previous `workflows`' keys)
    /// and the Item with a live Worker keeps its Worker.
    #[test]
    fn a_live_run_keeps_its_repositories() {
        let old: Value = serde_json::from_str(SCHEMA_5).unwrap();
        let dir = folder_with(&old);

        let store = Store::open(dir.path(), Arc::new(SystemClock)).unwrap();

        let state = &store.snapshot().state;
        let run = state.workspace.last().unwrap();
        let repos: Vec<&str> = run.repos.iter().map(String::as_str).collect();
        assert_eq!(repos, ["acme/api", "acme/demo"]);
        assert_eq!(run.id.as_str(), "run");
        let worker = state.items[&item_id("acme-demo-101")].worker.as_ref();
        assert_eq!(
            serde_json::to_value(worker).unwrap(),
            old["hud"]["items"]["acme-demo-101"]["worker"]
        );
        drop(store);
        let saved = committed(dir.path());
        assert_eq!(
            saved["hud"]["workspace"]["batches"]["run"]["repos"],
            json!(["acme/api", "acme/demo"])
        );
    }

    /// The chain: a schema-1 store (no hosts, gateway nor skills, with profiles) reaches
    /// schema 8 through every step.
    #[test]
    fn a_schema_1_store_still_opens() {
        let mut old: Value = serde_json::from_str(SCHEMA_5).unwrap();
        old["schema"] = json!(1);
        let fields = old.as_object_mut().unwrap();
        for key in ["hosts", "gateway", "skills"] {
            fields.remove(key);
        }
        let dir = folder_with(&old);

        let saved = committed(dir.path());

        assert_eq!(saved["schema"], 13);
        assert_eq!(saved.get("profiles"), None);
        assert!(
            saved.get("skills").is_none(),
            "user-flow P4: the skills moved into the flows"
        );
        assert_eq!(
            saved["hud"]["workspace"]["batches"]["run"]["repos"],
            json!(["acme/api", "acme/demo"])
        );
    }

    /// The step is total: a store with no Run, a Run with no `workflows`, or `workflows` of
    /// another shape opens (a failed open is exit 4).
    #[test]
    fn the_profiles_step_reads_any_run() {
        for run in [
            Value::Null,
            json!({"state": "stopped", "iteration": null,
                "scope": {"type": "repo", "repo": "acme/demo", "label": null}}),
            json!({"state": "stopped", "iteration": null,
                "scope": {"type": "repo", "repo": "acme/demo", "label": null},
                "workflows": 5}),
        ] {
            let mut old: Value = serde_json::from_str(SCHEMA_5).unwrap();
            old["hud"]["run"] = run.clone();
            let migrated = super::migrate_profiles_out(old);
            assert_eq!(migrated["schema"], 6, "{run}");
            assert_eq!(migrated.get("profiles"), None, "{run}");
            assert_eq!(migrated["hud"]["run"].get("workflows"), None, "{run}");
            let dir = folder_with(&migrated);
            assert!(
                Store::open(dir.path(), Arc::new(SystemClock)).is_ok(),
                "{run}"
            );
        }
    }

    /// The schema-5 store read as schema 6, as user-flow P1 wrote it.
    fn schema_6() -> Value {
        let old: Value = serde_json::from_str(SCHEMA_5).unwrap();
        super::migrate_profiles_out(old)
    }

    /// User-flow P2 Task 1: the `attach` Questions go; their Item keeps its live Worker, and
    /// every other Question stays.
    #[test]
    fn a_schema_6_store_drops_attach_questions_and_keeps_the_worker() {
        let old = schema_6();
        assert_eq!(old["schema"], 6);
        assert_eq!(old["hud"]["questions"]["acme-demo-101-4"]["kind"], "attach");
        let dir = folder_with(&old);

        let store = Store::open(dir.path(), Arc::new(SystemClock)).unwrap();

        let state = &store.snapshot().state;
        let kept: Vec<&str> = state.questions.keys().map(QuestionId::as_str).collect();
        assert_eq!(
            kept,
            [
                "acme-demo-101-1",
                "acme-demo-101-2",
                "acme-demo-101-3",
                "acme-demo-101-5",
                "acme-demo-105-1"
            ]
        );
        let worker = state.items[&item_id("acme-demo-101")].worker.as_ref();
        assert_eq!(
            serde_json::to_value(worker).unwrap(),
            old["hud"]["items"]["acme-demo-101"]["worker"]
        );
        drop(store);
        assert_eq!(committed(dir.path())["schema"], 13);
    }

    /// User-flow P2 Task 1: a stored `copilot` row (a `repoSetup` doc's, a proposal's) reads
    /// as a PR bot in the `review` row; `never` sets no `review`.
    #[test]
    fn an_old_copilot_row_reads_as_a_pr_bot() {
        let mut old = schema_6();
        old["inbox"]["1793353600000-repoSetup-a"] = json!({"kind": "repoSetup",
            "repo": "acme/demo", "rows": {"copilot": "opus-tier", "mergeAsk": false},
            "at": "2026-10-28T09:40:00Z", "doneAt": "2026-10-28T09:40:01Z", "note": null});
        old["inbox"]["1793353600001-repoSetup-b"] = json!({"kind": "repoSetup",
            "repo": "acme/api", "rows": {"copilot": "never"},
            "at": "2026-10-28T09:40:00Z", "doneAt": "2026-10-28T09:40:01Z", "note": null});
        old["hud"]["repos"] = json!({"acme/demo": {"state": "confirmed",
            "proposal": {"setup": {"copilot": "always"}, "sources": {"copilot": {"kind": "proposed"}},
                "noTests": false},
            "connectedAt": "2026-10-28T09:00:00Z"}});
        let dir = folder_with(&old);

        let store = Store::open(dir.path(), Arc::new(SystemClock)).unwrap();

        let snapshot = store.snapshot();
        let feature = |repo: &str| {
            crate::domain::flow::flow_of(
                &snapshot.state,
                &snapshot.inbox,
                repo,
                &crate::domain::FlowId::feature(),
            )
        };
        // P4: the review and the merge ask moved into acme/demo's flows doc.
        let demo = feature("acme/demo");
        assert!(
            demo.review()
                .has_pr_bot(crate::domain::ai_reviewer::AiReviewer::Copilot)
        );
        assert!(!demo.merge_asks());
        let proposal = &snapshot.state.repos[&RepoName::new("acme/demo").unwrap()]
            .proposal
            .as_ref()
            .unwrap();
        assert!(proposal.sources.is_empty());
        assert_eq!(
            feature("acme/api").review(),
            crate::domain::review::ReviewSetup::default()
        );
    }

    /// User-flow P2 Tasks 1 and 3: an open doubt card of a plan goes (a doubt card answered
    /// before stays), and every plan the user has not approved is reviewed again so the next
    /// Board commit asks its Plan card: the doubted one, and one the reviewer alone approved
    /// before its Item started. One the reviewer approved whose Item started is the user's.
    #[test]
    fn a_schema_6_store_drops_open_doubt_cards_and_asks_each_plan_again() {
        use crate::domain::ItemId;
        use crate::domain::planner::PlanApprover;
        let mut old = schema_6();
        let doubt = |asked: &str| {
            json!({"kind": "confirm", "item": "acme-demo-102",
            "question": "Start #102 with this plan?", "recommended": null,
            "evidence": "The reviewer doubts it.", "options": ["Yes", "No"], "draft": "the plan",
            "askedAt": asked})
        };
        old["hud"]["questions"]["acme-demo-102-plan-1"] = doubt("2026-10-28T09:20:00Z");
        old["hud"]["questions"]["acme-demo-102-plan-2"] = doubt("2026-10-28T09:25:00Z");
        old["inbox"]["1793353500000-answer-plan"] = json!({"kind": "answer",
            "question": "acme-demo-102-plan-1", "questionAskedAt": "2026-10-28T09:20:00Z",
            "answer": "Change it", "attachments": [], "at": "2026-10-28T09:21:00Z",
            "doneAt": "2026-10-28T09:21:01Z", "note": null});
        old["hud"]["items"]["acme-demo-102"]["plan"] = json!({"text": "the plan", "rounds": 1});
        old["hud"]["items"]["acme-demo-111"]["plan"] =
            json!({"text": "plan B", "approved": "reviewer"});
        old["hud"]["items"]["acme-demo-101"]["plan"] =
            json!({"text": "plan C", "approved": "reviewer"});
        let dir = folder_with(&old);

        let store = Store::open(dir.path(), Arc::new(SystemClock)).unwrap();

        let state = &store.snapshot().state;
        assert!(
            state
                .questions
                .contains_key(&QuestionId::new("acme-demo-102-plan-1").unwrap())
        );
        assert!(
            !state
                .questions
                .contains_key(&QuestionId::new("acme-demo-102-plan-2").unwrap())
        );
        let plan = |id: &str| {
            let plan = state.items[&ItemId::new(id).unwrap()].plan.clone().unwrap();
            (plan.approved, plan.reviewing)
        };
        assert_eq!(
            plan("acme-demo-102"),
            (None, Some(1)),
            "doubted: reviewed again"
        );
        assert_eq!(
            plan("acme-demo-111"),
            (None, Some(0)),
            "not started: reviewed again"
        );
        assert_eq!(
            plan("acme-demo-101"),
            (Some(PlanApprover::User), None),
            "started on it: kept"
        );
    }

    // --- user-flow P3 Task 1: schema 7 to 8, the Run becomes the workspace ---------------

    /// F2: main's own schema-7 store with a live Run past its gate (a Left out row, a
    /// working Worker), its temp paths written as `/data/…`.
    const SCHEMA_7_LIVE: &str = include_str!("../../../fixtures/stores/schema-7-live-run.json");

    /// F2: the same Run waiting at its open gate `run-1`.
    const SCHEMA_7_GATE_OPEN: &str =
        include_str!("../../../fixtures/stores/schema-7-gate-open.json");

    /// The store `old` opened from a data folder of its own.
    fn opened(old: &Value) -> (tempfile::TempDir, Store) {
        let dir = folder_with(old);
        let store = Store::open(dir.path(), Arc::new(SystemClock)).unwrap();
        (dir, store)
    }

    /// Review Focus 1: a live Run opens as batch `run`, open, with its source (the project
    /// scope with no view reads as an iteration), its name and mark (the start doc's
    /// `maxWorkers` goes, issue #35), its `beganAt`, its repositories and its board; each Item is
    /// in it, and the working Worker stays on its Item.
    /// §10 rule 1: the migrated batch keeps the Run's rule for new Items. Every repository
    /// under the old default `newItems: auto` starts them (`start`); one taken `repoSettings`
    /// doc of a repository of the Run setting `gate` makes the batch ask (`ask`).
    #[test]
    fn a_migrated_runs_new_items_follow_its_repositories_rule() {
        let old: Value = serde_json::from_str(SCHEMA_7_LIVE).unwrap();
        let (_dir, store) = opened(&old);
        assert_eq!(
            store.snapshot().state.workspace.live().unwrap().new_items,
            super::NewItems::Start,
            "the default auto starts them"
        );

        for (rule, expected) in [
            ("gate", super::NewItems::Ask),
            ("auto", super::NewItems::Start),
        ] {
            let mut gated = old.clone();
            gated["inbox"]["1795177300000-settings-g"] = json!({
                "kind": "repoSettings", "repo": "acme/api", "newItems": rule,
                "at": "2026-11-01T11:00:00.000Z", "doneAt": "2026-11-01T11:00:00.000Z",
                "note": null
            });
            let (_dir, store) = opened(&gated);
            assert_eq!(
                store.snapshot().state.workspace.live().unwrap().new_items,
                expected,
                "{rule}"
            );
        }
    }

    #[test]
    fn a_schema_7_live_run_opens_as_batch_run_with_its_worker() {
        let old: Value = serde_json::from_str(SCHEMA_7_LIVE).unwrap();
        let (dir, store) = opened(&old);

        let state = &store.snapshot().state;
        let batch = state.workspace.live().unwrap();
        assert_eq!(batch.id.as_str(), "run");
        assert_eq!(batch.state, crate::domain::BatchState::Open);
        assert_eq!(
            serde_json::to_value(&batch.source).unwrap(),
            json!({"type": "iteration", "project": "acme/7"})
        );
        assert_eq!(
            (batch.name.as_str(), batch.mark.as_str()),
            ("My iteration in acme/7", "I4")
        );
        assert_eq!(batch.began_at, 1_795_177_302_878);
        assert!(batch.boarded);
        let repos: Vec<&str> = batch.repos.iter().map(String::as_str).collect();
        assert_eq!(repos, ["acme/api", "acme/demo"]);
        assert!(
            state
                .items
                .values()
                .all(|item| item.batch == Some(batch.id.clone()))
        );
        let worker = state.items[&item_id("acme-demo-17")].worker.as_ref();
        assert_eq!(
            serde_json::to_value(worker).unwrap(),
            old["hud"]["items"]["acme-demo-17"]["worker"]
        );
        assert_eq!(
            state
                .workspace
                .usage
                .as_ref()
                .map(|usage| usage.model_id.as_str()),
            old["hud"]["run"]["agent"]["modelId"].as_str()
        );
        assert_eq!(state.workspace.trusted.len(), 2);
        let begin = crate::domain::rules::resume(state).unwrap();
        assert_eq!((begin.batch.as_str(), begin.resumed), ("run", true));
        drop(store);
        let saved = committed(dir.path());
        assert_eq!(saved["schema"], 13);
        assert_eq!(saved["hud"].get("run"), None);
        for key in [
            "maxRatings",
            "ratingsUsed",
            "maxStarts",
            "startsUsed",
            "lastWake",
            "nextWake",
        ] {
            assert_eq!(
                saved["hud"]["workspace"]["batches"]["run"].get(key),
                None,
                "{key}"
            );
        }
        assert_eq!(
            saved["inbox"].get("1793534400000-start-a1"),
            None,
            "the taken start doc goes"
        );
        assert!(
            saved["inbox"].get("1793534400005-answer-g").is_some(),
            "the gate's answer stays"
        );
    }

    /// Review Focus 1: the open gate `run-1` of a migrated Run is the batch's start card: its
    /// Yes with a left-out row admits the others and derives Left out for that row.
    #[test]
    fn an_open_start_card_stays_answerable_after_the_migration() {
        use crate::domain::start_card::{Admission, admission, is_gate};
        let old: Value = serde_json::from_str(SCHEMA_7_GATE_OPEN).unwrap();
        let (_dir, store) = opened(&old);
        let snapshot = store.snapshot();
        let state = &snapshot.state;
        let gate_id = QuestionId::new("run-1").unwrap();
        let gate = &state.questions[&gate_id];
        assert!(is_gate(&gate_id, gate));
        let mut inbox = store.inbox().clone();
        let answer: crate::domain::InboxDoc = serde_json::from_value(json!({
            "kind": "answer", "question": "run-1", "questionAskedAt": gate.asked_at(),
            "answer": "Yes", "leftOut": ["acme-api-5"], "attachments": [],
            "at": "2026-11-20T12:30:00.000Z", "doneAt": null, "note": null
        }))
        .unwrap();
        let answer_id = crate::domain::InboxId::new("1795177900000-answer-g").unwrap();
        let now = crate::domain::Timestamp::new("2026-11-20T12:30:00.000Z").unwrap();
        let taking = crate::domain::rules::in_context(&now, &[], |ctx| {
            crate::domain::rules::take(
                state,
                &inbox,
                &answer_id,
                &answer,
                ctx,
                crate::domain::rules::BoardCommit::Landed,
            )
        });
        let Some(crate::domain::rules::Taking::Taken(patch)) = taking else {
            panic!("{taking:?}");
        };
        assert_eq!(patch.inbox[&answer_id].done_at(), Some(&now));
        inbox.extend(patch.inbox);
        let next = patch.state.unwrap();
        assert_eq!(
            admission(&next, &inbox, &item_id("acme-api-5")),
            Admission::LeftOut
        );
        assert_eq!(
            admission(&next, &inbox, &item_id("acme-demo-17")),
            Admission::Admitted
        );
        assert_eq!(
            next.items[&item_id("acme-api-5")].next.as_deref(),
            Some(crate::domain::start_card::LEFT_OUT)
        );
    }

    /// The migrated gate `run-1` answered `text` with `rows`, taken on the F2 store: the
    /// `Taking`.
    fn migrated_gate_answer(text: &str, rows: &Value) -> Option<crate::domain::rules::Taking> {
        let old: Value = serde_json::from_str(SCHEMA_7_GATE_OPEN).unwrap();
        let (_dir, store) = opened(&old);
        let snapshot = store.snapshot();
        let state = &snapshot.state;
        let gate = &state.questions[&QuestionId::new("run-1").unwrap()];
        let mut inbox = store.inbox().clone();
        let answer: crate::domain::InboxDoc = serde_json::from_value(json!({
            "kind": "answer", "question": "run-1", "questionAskedAt": gate.asked_at(),
            "answer": text, "rows": rows, "attachments": [],
            "at": "2026-11-20T12:30:00.000Z", "doneAt": null, "note": null
        }))
        .unwrap();
        let answer_id = crate::domain::InboxId::new("1795177900000-answer-g").unwrap();
        inbox.insert(answer_id.clone(), answer.clone());
        let now = crate::domain::Timestamp::new("2026-11-20T12:30:00.000Z").unwrap();
        crate::domain::rules::in_context(&now, &[], |ctx| {
            crate::domain::rules::take(
                state,
                &inbox,
                &answer_id,
                &answer,
                ctx,
                crate::domain::rules::BoardCommit::Landed,
            )
        })
    }

    /// m4 (Ruling R16) on the migrated batch: the open gate `run-1`'s No closes batch `run`, and
    /// every Item of it that has not ended leaves it (loose, waiting for the Yes); an ended one
    /// stays for its report.
    #[test]
    fn the_migrated_gates_no_frees_the_items_of_batch_run() {
        let taking = migrated_gate_answer("No", &json!([]));
        let Some(crate::domain::rules::Taking::Stops(patch)) = taking else {
            panic!("{taking:?}");
        };
        let next = patch.state.unwrap();
        let run = &next.workspace.batches[&crate::domain::BatchId::new("run").unwrap()];
        assert_eq!(run.state, crate::domain::BatchState::Closed);
        for id in ["acme-demo-17", "acme-api-5"] {
            let item = &next.items[&item_id(id)];
            assert_eq!(item.batch, None, "{id} leaves batch run");
            assert!(item.held_for_yes, "{id} waits for the Yes");
        }
        assert_eq!(
            next.items[&item_id("acme-demo-10")]
                .batch
                .as_ref()
                .map(crate::domain::BatchId::as_str),
            Some("run"),
            "a done Item stays"
        );
    }

    /// D14's chips are a start card's: `rows` sent with the migrated gate's Yes set no
    /// `startOn` (the actor checks a `start` card's rows only).
    #[test]
    fn rows_on_the_migrated_gates_yes_set_nothing() {
        let taking = migrated_gate_answer(
            "Yes",
            &json!([{"item": "acme-demo-17", "tier": "c3/high", "host": "Nowhere"}]),
        );
        let Some(crate::domain::rules::Taking::Taken(patch)) = taking else {
            panic!("{taking:?}");
        };
        let next = patch.state.unwrap();
        assert_eq!(next.items[&item_id("acme-demo-17")].start_on, None);
    }

    /// F1: a stopped Run starts nothing again: no batch, its Items, its Questions and the
    /// answers to them dropped; a repository's own Question and its Setup stay.
    #[test]
    fn a_stopped_run_opens_as_an_empty_workspace() {
        let mut old: Value = serde_json::from_str(SCHEMA_7_LIVE).unwrap();
        old["hud"]["run"]["state"] = json!("stopped");
        for (id, kind) in [
            ("1793534400040-command-r", "retry"),
            ("1793534400041-command-s", "skip"),
        ] {
            old["inbox"][id] = json!({"kind": "command", "type": kind, "item": "acme-demo-17",
                "at": "2026-11-20T12:30:00.000Z", "doneAt": null, "note": null});
        }
        old["hud"]["questions"]["setup-acme--demo"] = json!({"kind": "confirm", "item": null,
            "repo": "acme/demo", "question": "Trust it?", "recommended": null, "evidence": "",
            "options": ["Yes", "No"], "draft": null, "askedAt": "2026-11-20T12:00:00.000Z"});
        let (_dir, store) = opened(&old);
        let snapshot = store.snapshot();
        assert!(snapshot.state.workspace.batches.is_empty());
        assert!(snapshot.state.items.is_empty());
        let questions: Vec<&str> = snapshot
            .state
            .questions
            .keys()
            .map(QuestionId::as_str)
            .collect();
        assert_eq!(questions, ["setup-acme--demo"]);
        assert!(
            store
                .inbox()
                .get(&crate::domain::InboxId::new("1793534400005-answer-g").unwrap())
                .is_none()
        );
        assert_eq!(
            snapshot.state.workspace.question_ids.get("run"),
            Some(&1),
            "the ids stay, so none is reused"
        );
        assert!(crate::domain::rules::resume(&snapshot.state).is_err());
        // Final review M2: an untaken `retry` or `skip` of a dropped Item is taken with a note,
        // so it never replays on an Item of the same id in a new batch.
        for (id, kind) in [
            ("1793534400040-command-r", "retry"),
            ("1793534400041-command-s", "skip"),
        ] {
            let doc = &store.inbox()[&crate::domain::InboxId::new(id).unwrap()];
            let crate::domain::InboxDoc::Command { done_at, note, .. } = doc else {
                panic!("{doc:?}");
            };
            assert!(done_at.is_some(), "{kind}: {doc:?}");
            assert_eq!(note.as_deref(), Some(super::RUN_STOPPED), "{kind}: {doc:?}");
            assert!(!doc.waits_to_be_taken(true), "{kind}");
        }
        // A Run with no id is an older store's: as a stopped one.
        let mut nameless: Value = serde_json::from_str(SCHEMA_7_LIVE).unwrap();
        nameless["hud"]["run"].as_object_mut().unwrap().remove("id");
        let (_dir, store) = opened(&nameless);
        assert!(store.snapshot().state.workspace.batches.is_empty());
    }

    /// D13: a Run killed before its Board commit opens as batch `run`, booting, and reads its
    /// source again at the first start.
    #[test]
    fn a_booting_run_reads_its_source_again() {
        let mut old: Value = serde_json::from_str(SCHEMA_7_LIVE).unwrap();
        old["hud"]["run"]["state"] = json!("booting");
        old["hud"]["run"].as_object_mut().unwrap().remove("boarded");
        let (_dir, store) = opened(&old);
        let state = &store.snapshot().state;
        let batch = state.workspace.live().unwrap();
        assert_eq!(batch.state, crate::domain::BatchState::Booting);
        assert!(!batch.boarded);
        let begin = crate::domain::rules::resume(state).unwrap();
        assert!(!begin.resumed, "read as a new batch's source");
    }

    /// A request-born Item (`source: "hud"`) of a live Run becomes loose work.
    #[test]
    fn request_items_become_loose() {
        let mut old: Value = serde_json::from_str(SCHEMA_7_LIVE).unwrap();
        old["hud"]["items"]["acme-demo-17"]["source"] = json!("hud");
        let (_dir, store) = opened(&old);
        let state = &store.snapshot().state;
        assert_eq!(state.items[&item_id("acme-demo-17")].batch, None);
        assert_eq!(
            state.items[&item_id("acme-api-5")]
                .batch
                .as_ref()
                .map(crate::domain::BatchId::as_str),
            Some("run")
        );
    }

    /// Every Question id prefix the Run counted stays counted, `run` too.
    #[test]
    fn question_ids_keep_every_key() {
        let mut old: Value = serde_json::from_str(SCHEMA_7_LIVE).unwrap();
        old["hud"]["run"]["questionIds"] = json!({"run": 4, "acme-demo-13": 2, "repo-acme-api": 1});
        let (_dir, store) = opened(&old);
        let ids = &store.snapshot().state.workspace.question_ids;
        assert_eq!(
            serde_json::to_value(ids).unwrap(),
            json!({"run": 4, "acme-demo-13": 2, "repo-acme-api": 1})
        );
    }

    /// An untaken `start` doc becomes a `newBatch` doc of the same id and source (its
    /// `maxWorkers` goes: a batch has no agents at once of its own, issue #35); a `stop` command
    /// goes.
    #[test]
    fn an_untaken_start_doc_becomes_a_new_batch_doc() {
        let mut old: Value = serde_json::from_str(SCHEMA_7_LIVE).unwrap();
        old["inbox"]["1795177400000-start-b"] = json!({"kind": "start",
            "scope": {"type": "project", "project": "acme/7", "view": 3},
            "toggles": {"copilot": true}, "maxWorkers": 3, "maxRatings": 4,
            "at": "2026-11-20T12:30:00.000Z", "doneAt": null, "note": null});
        old["inbox"]["1795177500000-command-s"] = json!({"kind": "command", "type": "stop",
            "item": null, "at": "2026-11-20T12:31:00.000Z", "doneAt": null, "note": null});
        let (_dir, store) = opened(&old);
        let doc = serde_json::to_value(
            &store.inbox()[&crate::domain::InboxId::new("1795177400000-start-b").unwrap()],
        )
        .unwrap();
        assert_eq!(
            doc,
            json!({"kind": "newBatch", "source": {"type": "view", "project": "acme/7", "view": 3},
                "name": null, "newItems": "ask",
                "at": "2026-11-20T12:30:00.000Z", "doneAt": null, "note": null})
        );
        assert!(
            store
                .inbox()
                .get(&crate::domain::InboxId::new("1795177500000-command-s").unwrap())
                .is_none()
        );
    }

    /// The newest `settings` doc's `maxWorkers` becomes each host's agents at once; the docs
    /// lose their caps.
    #[test]
    fn settings_max_workers_moves_to_each_host() {
        let mut old: Value = serde_json::from_str(SCHEMA_7_LIVE).unwrap();
        let settings = |workers: u8, done: &str| {
            json!({"kind": "settings", "maxWorkers": workers,
            "maxRatings": 3, "maxStarts": 2, "at": done, "doneAt": done, "note": null})
        };
        old["inbox"]["1795177000000-settings-a"] = settings(4, "2026-11-20T12:10:00.000Z");
        old["inbox"]["1795177100000-settings-b"] = settings(3, "2026-11-20T12:20:00.000Z");
        let (_dir, store) = opened(&old);
        assert!(
            store
                .hosts()
                .as_slice()
                .iter()
                .all(|host| host.settings.agents_at_once == 3)
        );
        let doc = serde_json::to_value(
            &store.inbox()[&crate::domain::InboxId::new("1795177100000-settings-b").unwrap()],
        )
        .unwrap();
        assert_eq!(
            doc,
            json!({"kind": "settings", "at": "2026-11-20T12:20:00.000Z",
                "doneAt": "2026-11-20T12:20:00.000Z", "note": null})
        );
        // With no settings doc a host keeps the default.
        let (_dir, plain) = opened(&serde_json::from_str(SCHEMA_7_LIVE).unwrap());
        assert!(
            plain
                .hosts()
                .as_slice()
                .iter()
                .all(|host| host.settings.agents_at_once == 2)
        );
    }

    /// A real schema-9 `store.json` (user-flow P4's build, from `schema-8-flows.json` with a
    /// second, WSL host added): two hosts, two connected repositories and the open batch `run`.
    const SCHEMA_9_P4: &str = include_str!("../../../fixtures/stores/schema-9-p4.json");

    /// User-flow P5 (D4, Review Focus 4): every machine of a P4 store may run agents, as it did.
    #[test]
    fn a_p4_store_opens_with_every_machine_ticked() {
        let old: Value = serde_json::from_str(SCHEMA_9_P4).unwrap();
        let (dir, store) = opened(&old);
        let hosts = store.hosts().as_slice();
        assert_eq!(hosts.len(), 2);
        assert!(hosts.iter().all(|host| host.settings.agents));
        drop(store);
        let saved = committed(dir.path());
        assert_eq!(saved["schema"], 13);
        assert!(
            saved["hosts"]
                .as_array()
                .unwrap()
                .iter()
                .all(|host| host["settings"]["agents"] == true),
            "{}",
            saved["hosts"]
        );
    }

    /// D1: a P4 store with a batch or a connected repository has passed setup, at the
    /// migration's time, so an existing user sees no first launch; and so has one with more
    /// hosts than a first start's one.
    #[test]
    fn a_p4_store_with_a_batch_or_a_repository_has_passed_setup() {
        let at = crate::domain::Timestamp::new("2026-11-27T10:00:00.000Z").unwrap();
        let clock = Arc::new(super::FixedClock(at.clone()));
        let old: Value = serde_json::from_str(SCHEMA_9_P4).unwrap();
        let dir = folder_with(&old);
        let store = Store::open(dir.path(), clock.clone()).unwrap();
        assert_eq!(store.state().workspace.setup_passed, Some(at.clone()));
        // A batch alone, a repository alone, or a second host alone each says so.
        let local = old["hosts"][0].clone();
        for (what, mut store_value) in [
            ("a batch", old.clone()),
            ("a repository", old.clone()),
            ("two hosts", old.clone()),
        ] {
            if what != "a batch" {
                store_value["hud"]["workspace"]["batches"] = json!({});
            }
            if what != "a repository" {
                store_value["hud"]["repos"] = json!({});
            }
            if what != "two hosts" {
                store_value["hosts"] = json!([local]);
            }
            let dir = folder_with(&store_value);
            let store = Store::open(dir.path(), clock.clone()).unwrap();
            assert_eq!(
                store.state().workspace.setup_passed,
                Some(at.clone()),
                "{what}"
            );
        }
        // None of them: the first launch shows.
        let mut bare = old;
        bare["hud"]["workspace"]["batches"] = json!({});
        bare["hud"]["repos"] = json!({});
        bare["hud"]["items"] = json!({});
        bare["hosts"] = json!([local]);
        let dir = folder_with(&bare);
        let store = Store::open(dir.path(), clock).unwrap();
        assert_eq!(store.state().workspace.setup_passed, None);
    }

    /// A schema-10 `store.json` that the P5 engine wrote (it opened `schema-9-p4.json`, turned the
    /// gateway on and paired two devices of invented names); its keys went through a `Value`, so
    /// they are sorted and the file is not byte-equal to a P5 build's own.
    const SCHEMA_10_P5: &str = include_str!("../../../fixtures/stores/schema-10-p5.json");

    /// User-flow P6 (Review Focus 5): every device of a P5 store keeps its id, name and token
    /// hash, and reads as paired with a code; the next commit writes the schema of this build.
    #[test]
    fn a_p5_store_opens_with_each_device_paired_with_a_code() {
        let old: Value = serde_json::from_str(SCHEMA_10_P5).unwrap();
        assert_eq!(old["schema"], 10);
        let (dir, store) = opened(&old);
        let devices = &store.gateway().devices;
        assert_eq!(devices.len(), 2);
        for (device, stored) in devices
            .iter()
            .zip(old["gateway"]["devices"].as_array().unwrap())
        {
            assert_eq!(device.paired_by, crate::domain::PairedBy::Code);
            assert_eq!(device.id.as_str(), stored["id"]);
            assert_eq!(device.name.as_str(), stored["name"]);
            assert_eq!(device.token_hash.as_str(), stored["tokenHash"]);
        }
        drop(store);
        let saved = committed(dir.path());
        assert_eq!(saved["schema"], 13);
        assert_eq!(saved["gateway"]["devices"][0]["pairedBy"], "code");
        assert_eq!(saved["gateway"]["devices"][1]["pairedBy"], "code");
    }

    /// The plan's store migration: a P5 store has "pair by itself" on. The default awaits the
    /// user's Task 5 ruling (`PAIR_BY_ITSELF_DEFAULT`): a flip is that line and this test.
    #[test]
    fn a_p5_store_has_pair_by_itself_on() {
        let old: Value = serde_json::from_str(SCHEMA_10_P5).unwrap();
        assert!(old["gateway"].get("pairByItself").is_none());
        let (dir, store) = opened(&old);
        assert!(store.gateway().pair_by_itself);
        drop(store);
        assert_eq!(committed(dir.path())["gateway"]["pairByItself"], true);
    }

    /// Schema 10 to 11 is the P6 step alone: a P5 store still in its first launch (no
    /// `setupPassed`, though it has a batch and two hosts) stays there.
    #[test]
    fn a_p5_store_in_its_first_launch_stays_in_it() {
        let mut old: Value = serde_json::from_str(SCHEMA_10_P5).unwrap();
        old["hud"]["workspace"]
            .as_object_mut()
            .unwrap()
            .remove("setupPassed");
        let (_dir, store) = opened(&old);
        assert_eq!(store.state().workspace.setup_passed, None);
    }

    /// A schema-11 `store.json` with two session-log records, as the build before bounded
    /// resources wrote them: one whose worktree was cleaned up (`cleanedAt`), one kept (no
    /// clean up). It has no `madeAt`, `keptAt`, `branch` or `stages`.
    const SCHEMA_11_RECORDS: &str = include_str!("../../../fixtures/stores/schema-11-records.json");

    /// Bounded resources, Task 2: a schema-11 store opens, each record is as it was (the new
    /// fields set to nothing), and the next commit writes the current schema with the records as they were.
    #[test]
    fn a_schema_11_store_opens_with_its_records_at_the_current_schema() {
        let old: Value = serde_json::from_str(SCHEMA_11_RECORDS).unwrap();
        assert_eq!(old["schema"], 11);
        let stored = &old["hud"]["sessionLogs"];
        assert_eq!(stored.as_array().map(Vec::len), Some(2));
        let (dir, store) = opened(&old);

        let records = &store.state().session_logs;
        assert_eq!(records.len(), 2);
        assert_eq!(
            records
                .iter()
                .map(|record| record.name.as_str())
                .collect::<Vec<_>>(),
            ["gh-7", "gh-9-plan"]
        );
        for record in records {
            assert_eq!(
                (
                    &record.made_at,
                    &record.kept_at,
                    &record.branch,
                    &record.stages
                ),
                (&None, &None, &None, &Vec::new()),
                "{record:?}"
            );
        }
        assert_eq!(records[0].cleaned_at, None, "the kept one");
        assert_eq!(records[1].cleaned_at, Some(1_796_000_000_000));
        drop(store);

        let saved = committed(dir.path());
        assert_eq!(saved["schema"], 13);
        assert_eq!(
            &saved["hud"]["sessionLogs"], stored,
            "the records are written as they were, with none of the new fields"
        );
    }

    /// A schema-12 `store.json` as the build before the Review desk wrote it: one Item on its
    /// PR, with no `requestedReview`, and one record of what Jarvis made.
    const SCHEMA_12_REVIEWS: &str = include_str!("../../../fixtures/stores/schema-12-reviews.json");

    /// The Review desk, Task 3a: a schema-12 store opens with its Items as they were (no review
    /// item among them) and its records, and the next commit writes schema 13 with both as
    /// they were: the new field reads as its default and is not written.
    #[test]
    fn a_schema_12_store_opens_as_13() {
        let old: Value = serde_json::from_str(SCHEMA_12_REVIEWS).unwrap();
        assert_eq!(old["schema"], 12);
        let (dir, store) = opened(&old);

        let items = &store.state().items;
        assert_eq!(items.len(), 1);
        assert!(
            items
                .values()
                .all(|item| item.requested_review.is_none() && item.issue_key().is_some())
        );
        drop(store);

        let saved = committed(dir.path());
        assert_eq!(saved["schema"], 13);
        assert_eq!(saved["hud"]["items"], old["hud"]["items"]);
        assert_eq!(saved["hud"]["sessionLogs"], old["hud"]["sessionLogs"]);
    }

    /// Issue #11: a store whose `repoSetup` doc holds a command with a long dash (typed before
    /// the long dash was refused) opens, the command as it was stored; a new doc that writes it
    /// back is refused, naming the row, until the user fixes it.
    #[test]
    fn a_stored_command_with_a_long_dash_opens_and_a_new_doc_with_it_is_refused() {
        let mut old: Value = serde_json::from_str(SCHEMA_10_P5).unwrap();
        let rows = json!({"devServer": {"command": "pnpm dev \u{2014}port 3001", "port": 3001,
            "workerPorts": 3011}});
        old["inbox"]["1793534400010-repoSetup-m"]["rows"] = rows.clone();
        let (_dir, mut store) = opened(&old);
        let snapshot = store.snapshot();
        let setup =
            crate::domain::repo_setup::setup_of(&snapshot.state, &snapshot.inbox, "acme/demo");
        let command = setup.dev_server.value.map(|server| server.command);
        assert_eq!(
            command.as_ref().map(ToString::to_string).as_deref(),
            Some("pnpm dev \u{2014}port 3001")
        );
        assert!(command.and_then(|command| command.refusal()).is_some());

        let doc: crate::domain::InboxDoc = serde_json::from_value(json!({"kind": "repoSetup",
            "repo": "acme/demo", "rows": rows, "at": "2026-12-01T09:00:00.000Z",
            "doneAt": null, "note": null}))
        .unwrap();
        let id = crate::domain::InboxId::new("1796000000000-repoSetup-n").unwrap();
        let refused = store.add_inbox(id, doc).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "the dev server's command: a long dash: use two hyphens (--)"
        );
    }

    /// `gateway.set`'s switch: given, it commits with the settings; absent, the stored one
    /// stays.
    #[test]
    fn the_switch_changes_only_when_given() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), Arc::new(SystemClock)).unwrap();
        let settings = super::GatewaySettings::new(true, 18800).unwrap();
        store.set_gateway(settings, Some(false)).unwrap();
        assert!(!store.gateway().pair_by_itself);
        store.set_gateway(settings, None).unwrap();
        assert!(!store.gateway().pair_by_itself);
        assert_eq!(committed(dir.path())["gateway"]["pairByItself"], false);
    }

    /// Final review, Task 15 M1: a store marks that the Remote HUD was ever on when its
    /// settings go on, and keeps the mark after it goes off; a store that never turned it on
    /// writes no mark.
    #[test]
    fn the_gateway_on_marks_the_store_for_good() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), Arc::new(SystemClock)).unwrap();
        let off = super::GatewaySettings::new(false, 18800).unwrap();
        store.set_gateway(off, None).unwrap();
        assert!(!store.gateway().was_ever_on());
        assert_eq!(committed(dir.path())["gateway"].get("everOn"), None);

        let on = super::GatewaySettings::new(true, 18800).unwrap();
        store.set_gateway(on, None).unwrap();
        store.set_gateway(off, None).unwrap();
        assert!(store.gateway().was_ever_on());
        assert_eq!(committed(dir.path())["gateway"]["everOn"], true);
    }

    /// D1: a new data folder shows the first launch.
    #[test]
    fn a_new_store_has_not_passed_setup() {
        let dir = tempfile::TempDir::new().unwrap();
        let store = Store::open(dir.path(), Arc::new(SystemClock)).unwrap();
        assert_eq!(store.state().workspace.setup_passed, None);
        assert!(store.hosts().as_slice()[0].settings.agents);
    }
}
