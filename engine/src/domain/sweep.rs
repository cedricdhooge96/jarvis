//! The sweep (bounded resources, Task 13): what really exists on each machine, compared with
//! the record of what Jarvis made (`log_purge::SessionLogs`, `HudState.sessionLogs`). This
//! release only reports; nothing is removed and no history line is written.
//!
//! Pure. `work::sweep` reads each machine that is up ([`Reality`]: its `claude agents` rows,
//! the worktrees of each clone of a repository with a setup, the helper's stage folders, the
//! processes in Jarvis's worktrees, the setups' listening ports and the Docker containers);
//! [`compare`] puts each thing it finds under one heading of its machine's [`MachineReport`]:
//!
//! - **named and in use** ([`InUse`]): a thing a record names whose Item has not ended, or
//!   whose record is younger than [`SWEEP_MIN_AGE`] (a start in flight is never a leftover), or
//!   a kept worktree younger than [`KEPT_DAYS`];
//! - **kept** ([`MachineReport::Known::kept`]): a worktree the clean-up card's Keep kept
//!   [`KEPT_DAYS`] ago or more;
//! - **leftover** ([`Leftover`]): each record of `clean_up::leftovers` (an ended Item whose
//!   clean up never landed and that no Keep kept) older than [`SWEEP_MIN_AGE`], whose Item's
//!   newest line (its end, after any start) is that old too and which is not in its clean up
//!   (`FlowStep::CleanUp`, Ruling R13: a clean up that runs or waits for its card's answer is in
//!   use), with what of it the machine still holds; listed even when the machine holds none of
//!   it. What of it was not read is said so, never shown as none: [`Leftover::worktree_read`]
//!   (no clone of its repository was read there), and its rows, processes and containers as
//!   `None` when those reads did not run (its processes and containers too when its worktree
//!   was not read);
//! - **not in the record** ([`Unnamed`]): a `gh-*` row, a `.claude/worktrees/gh-*` worktree or a
//!   stage folder that no record names, and the processes and containers in such a worktree.
//!   A person's own `claude --worktree` lives in the same folder (anti-goal 7): it is listed
//!   here, never as a leftover.
//!
//! A thing is named by a record of its machine when: a worktree is
//! `<clone>/.claude/worktrees/<name>` of a clone of the record's repository (paths compare by
//! component), or is on the branch `worktree-<name>` or the record's own branch there; a row's
//! job id is in the record's `ids`, or (a start that may have run, whose id never landed,
//! Rulings R7 and R9) the row has the record's name and runs in a clone of its repository; a
//! stage folder is in its `stages`; a process or a container is in a named worktree.
//!
//! A machine that did not answer is [`MachineReport::Unknown`], never absent: its records stay
//! and nothing on it is a leftover (Review Focus 1). A record names its machine (`host`); one
//! on a machine no longer in the [`HostList`] is listed under that name as unknown, and one
//! that names none (stored before user-flow P3 Task 7) belongs to the first machine in order
//! whose read holds a clone of its repository, else to no machine (`None`), unknown.
//!
//! A listening port is the QA server's when it is a setup's fixed QA port
//! ([`Reality::qa_ports`]), else a dev server's ([`PortKind`]).
//!
//! [`containers_of`] reads `docker ps -a --format json`'s lines (with each container's image
//! and state); [`program_of`] keeps a
//! process's program name only, never its arguments (they can hold a secret).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::HudState;
use super::agents::AgentRow;
use super::clean_up;
use super::flow_step::FlowStep;
use super::host::{HostList, HostName};
use super::ids::{ItemId, RepoName, Timestamp};
use super::log_purge::SessionLogs;

/// How old a record must be before a thing it names can be a leftover: a start in flight is
/// left alone (Review Focus 3).
pub(crate) const SWEEP_MIN_AGE: Duration = Duration::from_mins(10);

/// How often the sweep reads every machine that is up, besides the engine's start and each
/// helper connect.
pub(crate) const SWEEP_EVERY: Duration = Duration::from_mins(15);

/// How many days after its keep a kept worktree is listed as kept.
pub(crate) const KEPT_DAYS: u64 = 14;

/// A day in milliseconds.
const DAY_MILLIS: u64 = 24 * 60 * 60 * 1000;

/// The folder under a clone that holds the `claude --worktree` worktrees.
const WORKTREES: [&str; 2] = [".claude", "worktrees"];

/// The lead of every Worker's and Agent's name (`WorkerName`).
const NAME_LEAD: &str = "gh-";

/// The Docker Compose label that names a container's project folder.
const COMPOSE_DIR: &str = "com.docker.compose.project.working_dir";

/// One folder of the helper's stage folder, as a `stages` reply lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageInfo {
    /// Its name.
    pub folder: String,
    /// The bytes of the files in it, links not followed.
    pub bytes: u64,
    /// The newest change of it or of anything in it, in milliseconds since 1970.
    pub modified_ms: u64,
}

/// A process whose working folder is in a root, as a `procs` reply lists it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcInfo {
    /// Its pid.
    pub pid: u32,
    /// The root its working folder is in, as the request named it.
    pub root: PathBuf,
    /// Its command line (Linux) or name (macOS). It can hold a secret: its `Debug` prints its
    /// length only.
    pub command: String,
}

impl std::fmt::Debug for ProcInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProcInfo")
            .field("pid", &self.pid)
            .field("root", &self.root)
            .field("command", &self.command.len())
            .finish()
    }
}

/// One worktree `git worktree list --porcelain` listed in a clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorktreeSeen {
    /// The repository of the clone.
    pub repo: RepoName,
    /// The clone it was listed in.
    pub clone: PathBuf,
    /// The worktree's folder.
    pub path: PathBuf,
    /// Its branch, without `refs/heads/`; none when detached.
    pub branch: Option<String>,
    /// The bytes under it; none when not measured (not a Jarvis-looking worktree, or the
    /// helper could not read it).
    pub bytes: Option<u64>,
}

/// One Docker container, as `docker ps -a --format json` lists it, with its Compose project
/// folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContainerSeen {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its Compose project's folder (`com.docker.compose.project.working_dir`).
    pub working_dir: PathBuf,
    /// Its image.
    pub image: String,
    /// Its state (`running`, `exited`, ...); none when the line did not say.
    pub state: Option<String>,
}

/// What a setup serves on a listening port.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PortKind {
    /// A dev server: a repository's own or a Worker's.
    DevServer,
    /// The QA server, on the setup's fixed QA port.
    QaServer,
}

/// What the sweep knows of Docker on a machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Docker {
    /// `docker` is not on the machine's path.
    #[default]
    Absent,
    /// `docker` is there but its list did not read (its daemon is not running, say): its
    /// containers are unknown.
    Unread,
    /// Not asked: the machine has no clone to run it in, so its containers are unknown.
    NoClone,
    /// Its containers were read.
    Read,
}

/// What one sweep read on one machine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Reality {
    /// `claude agents --json --all`.
    pub rows: Vec<AgentRow>,
    /// Whether the rows were read: false when the machine has no clone to read them in, so
    /// they are unknown, never none.
    pub rows_read: bool,
    /// Every worktree of each clone of a repository with a setup or a record, its main one too.
    pub worktrees: Vec<WorktreeSeen>,
    /// The repositories whose clones' worktrees were read there: a record of another
    /// repository has its worktree unknown.
    pub repos_read: BTreeSet<RepoName>,
    /// The helper's stage folders.
    pub stages: Vec<StageInfo>,
    /// The processes in Jarvis-looking worktrees.
    pub procs: Vec<ProcInfo>,
    /// Whether the helper can read processes' folders on its system (not on Windows): false
    /// means the processes are unknown, never none.
    pub procs_read: bool,
    /// The setups' ports (each dev server's, its Worker ports and the fixed QA port) that
    /// accept a connect.
    pub listening: Vec<u16>,
    /// The setups' fixed QA ports: a listening port among them is the QA server's.
    pub qa_ports: BTreeSet<u16>,
    /// The containers with a Compose project folder.
    pub containers: Vec<ContainerSeen>,
    /// What is known of Docker there.
    pub docker: Docker,
}

/// One machine's read: what it holds, or that it did not answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Seen {
    /// Every read answered.
    Known(Reality),
    /// The machine is down, or a read failed.
    Unknown,
}

/// The record of a thing: its Item and the Worker's or Agent's name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Owner {
    /// The Item.
    pub item: ItemId,
    /// The Worker's or Agent's name (its worktree's).
    pub name: String,
}

/// A row a record names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NamedRow {
    /// Whose it is.
    pub owner: Owner,
    /// Its job id.
    pub id: String,
    /// `working`, `blocked`, `done` or `stopped`, as the row says.
    pub state: Option<String>,
}

/// A worktree a record names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NamedWorktree {
    /// Whose it is.
    pub owner: Owner,
    /// Its folder.
    pub path: PathBuf,
    /// The bytes under it, when measured.
    pub bytes: Option<u64>,
}

/// A worktree the card's Keep kept [`KEPT_DAYS`] ago or more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeptWorktree {
    /// The worktree.
    pub worktree: NamedWorktree,
    /// Whole days since the keep.
    pub days: u64,
}

/// A process in a worktree a record names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NamedProc {
    /// Whose worktree it runs in.
    pub owner: Owner,
    /// Its pid.
    pub pid: u32,
    /// Its program's name ([`program_of`]).
    pub program: String,
}

/// A container whose Compose project is in a worktree a record names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NamedContainer {
    /// Whose worktree it is in.
    pub owner: Owner,
    /// Its name.
    pub name: String,
    /// Its image.
    pub image: String,
    /// Its state, when Docker said it.
    pub state: Option<String>,
}

/// A listening port of a setup, with the Item whose Worker serves on it, when one does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PortSeen {
    /// The port.
    pub port: u16,
    /// The Item whose Worker's dev server port it is.
    pub item: Option<ItemId>,
    /// What the setup serves on it.
    pub kind: PortKind,
}

/// The things a record names that are in use, and what is known of the machine's reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct InUse {
    /// Its sessions.
    pub sessions: Vec<NamedRow>,
    /// Whether the rows were read ([`Reality::rows_read`]).
    pub rows_read: bool,
    /// Its worktrees (a kept one younger than [`KEPT_DAYS`] too).
    pub worktrees: Vec<NamedWorktree>,
    /// The setups' listening ports.
    pub ports: Vec<PortSeen>,
    /// The processes in its worktrees.
    pub procs: Vec<NamedProc>,
    /// Whether the processes were read ([`Reality::procs_read`]).
    pub procs_read: bool,
    /// The containers in its worktrees.
    pub containers: Vec<NamedContainer>,
    /// What is known of Docker.
    pub docker: Docker,
}

/// A record of an ended Item whose clean up never landed, and what of it the machine holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Leftover {
    /// Whose it is.
    pub owner: Owner,
    /// Its repository.
    pub repo: RepoName,
    /// When its Item ended (its newest history line, epoch ms); none when the Item left the
    /// state.
    pub ended_at: Option<u64>,
    /// Its worktree, when the machine holds it.
    pub worktree: Option<NamedWorktree>,
    /// Whether a clone of its repository was read there: only then does no `worktree` mean
    /// the machine holds none of it.
    pub worktree_read: bool,
    /// Its rows' job ids; none when the rows were not read.
    pub rows: Option<Vec<String>>,
    /// Its stage folders that are there.
    pub stages: Vec<StageInfo>,
    /// The processes in its worktree; none when they were not read, or when its worktree was
    /// not read (`worktree_read`).
    pub procs: Option<Vec<NamedProc>>,
    /// The containers in its worktree; none when Docker's list was not read, or when its
    /// worktree was not read.
    pub containers: Option<Vec<NamedContainer>>,
}

/// A thing on a machine that no record names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unnamed {
    /// A `gh-*` row.
    Row {
        /// Its job id.
        id: String,
        /// Its name.
        name: String,
        /// Its state.
        state: Option<String>,
    },
    /// A `.claude/worktrees/gh-*` worktree.
    Worktree {
        /// Its folder.
        path: PathBuf,
        /// The bytes under it, when measured.
        bytes: Option<u64>,
    },
    /// A stage folder.
    Stage(StageInfo),
    /// A process in such a worktree.
    Proc {
        /// Its pid.
        pid: u32,
        /// Its program's name.
        program: String,
        /// The worktree.
        root: PathBuf,
    },
    /// A container in such a worktree.
    Container {
        /// Its name.
        name: String,
        /// The worktree.
        root: PathBuf,
    },
}

/// One machine's report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MachineReport {
    /// The machine did not answer (or is no longer listed): what Jarvis made there is unknown.
    Unknown,
    /// The machine answered.
    Known {
        /// The records of ended Items whose clean up never landed.
        leftovers: Vec<Leftover>,
        /// The worktrees kept [`KEPT_DAYS`] ago or more.
        kept: Vec<KeptWorktree>,
        /// What no record names.
        unnamed: Vec<Unnamed>,
        /// What the records name that is in use.
        live: InUse,
    },
}

/// What one sweep found, by machine: each machine of the [`HostList`], each machine a record
/// names that is no longer listed, and (`None`) the records that name no machine no read
/// placed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SweepReport {
    /// Each machine's report.
    pub machines: BTreeMap<Option<HostName>, MachineReport>,
}

/// Compares the record in `state` with what each machine holds (`seen`, by machine; a machine
/// of `hosts` that `seen` leaves out did not answer) at `now`. Reports only.
#[must_use]
pub(crate) fn compare(
    state: &HudState,
    hosts: &HostList,
    seen: &BTreeMap<Option<HostName>, Seen>,
    now: &Timestamp,
) -> SweepReport {
    let now_ms = u64::try_from(now.epoch_millis()).unwrap_or_default();
    let ended: BTreeSet<Owner> = clean_up::leftovers(state)
        .into_iter()
        .map(|(item, name)| Owner {
            item,
            name: name.as_str().to_owned(),
        })
        .collect();
    let listed: Vec<&HostName> = hosts.as_slice().iter().map(|host| &host.name).collect();
    let known = |host: &HostName| match seen.get(&Some(host.clone())) {
        Some(Seen::Known(reality)) => Some(reality),
        _ => None,
    };
    let mut records: BTreeMap<Option<HostName>, Vec<&SessionLogs>> = BTreeMap::new();
    for record in &state.session_logs {
        let at = record.host.clone().or_else(|| {
            listed
                .iter()
                .find(|host| known(host).is_some_and(|reality| holds_clone(reality, &record.repo)))
                .map(|host| (*host).clone())
        });
        records.entry(at).or_default().push(record);
    }
    let mut machines = BTreeMap::new();
    for host in &listed {
        let here = records
            .get(&Some((*host).clone()))
            .map_or(&[][..], Vec::as_slice);
        let report = known(host).map_or(MachineReport::Unknown, |reality| {
            Machine {
                state,
                host,
                reality,
                records: here,
                ended: &ended,
                now_ms,
            }
            .report()
        });
        machines.insert(Some((*host).clone()), report);
    }
    // A machine no longer listed, or no machine: what its records name is unknown. A record
    // whose clean up landed names nothing that should be there.
    for (at, here) in &records {
        if !machines.contains_key(at) && here.iter().any(|record| record.cleaned_at.is_none()) {
            machines.insert(at.clone(), MachineReport::Unknown);
        }
    }
    SweepReport { machines }
}

/// Whether `reality` holds a clone of `repo` it read.
fn holds_clone(reality: &Reality, repo: &RepoName) -> bool {
    reality.repos_read.contains(repo)
}

/// The name of `worktree` when it is a Jarvis-looking one, `<clone>/.claude/worktrees/gh-*`.
fn worktree_name(worktree: &WorktreeSeen) -> Option<&str> {
    let folder = worktree.clone.join(WORKTREES[0]).join(WORKTREES[1]);
    if worktree.path.parent() != Some(folder.as_path()) {
        return None;
    }
    worktree
        .path
        .file_name()?
        .to_str()
        .filter(|name| name.starts_with(NAME_LEAD))
}

/// Whether `worktree` is a Jarvis-looking one, `<clone>/.claude/worktrees/gh-*`: the ones the
/// sweep measures and reads the processes of.
#[must_use]
pub(crate) fn is_jarvis_looking(worktree: &WorktreeSeen) -> bool {
    worktree_name(worktree).is_some()
}

/// The worktrees `git worktree list --porcelain` printed in a clone of `repo`, each with its
/// branch (none when detached or bare), none measured. The first one listed is the clone's
/// own: its folder, as git names it, is each one's `clone`, so a clone folder reached through
/// a link compares with the worktrees' folders as git prints them.
#[must_use]
pub(crate) fn worktrees_of(repo: &RepoName, text: &str) -> Vec<WorktreeSeen> {
    let mut found: Vec<(PathBuf, Option<String>)> = Vec::new();
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            found.push((PathBuf::from(path), None));
        } else if let Some(branch) = line.strip_prefix("branch ")
            && let Some((_, last)) = found.last_mut()
        {
            *last = Some(
                branch
                    .strip_prefix("refs/heads/")
                    .unwrap_or(branch)
                    .to_owned(),
            );
        }
    }
    let clone = found
        .first()
        .map(|(path, _)| path.clone())
        .unwrap_or_default();
    found
        .into_iter()
        .map(|(path, branch)| WorktreeSeen {
            repo: repo.clone(),
            clone: clone.clone(),
            path,
            branch,
            bytes: None,
        })
        .collect()
}

/// The program's name of a process's `command`: the file name of its first word, never its
/// arguments, which can hold a secret.
#[must_use]
pub(crate) fn program_of(command: &str) -> String {
    let first = command.split_whitespace().next().unwrap_or_default();
    first
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// The containers `docker ps -a --format json` printed (one JSON object per line, its
/// `Labels` one `k=v,k=v` string): each with a Compose project folder; a line that does not
/// read, or a container with no such label, is left out.
#[must_use]
pub(crate) fn containers_of(text: &str) -> Vec<ContainerSeen> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Line {
        #[serde(rename = "ID")]
        id: String,
        #[serde(default)]
        names: String,
        #[serde(default)]
        labels: String,
        #[serde(default)]
        image: String,
        #[serde(default)]
        state: Option<String>,
    }
    text.lines()
        .filter_map(|line| serde_json::from_str::<Line>(line.trim()).ok())
        .filter_map(|line| {
            let dir = line.labels.split(',').find_map(|label| {
                let (key, value) = label.split_once('=')?;
                (key == COMPOSE_DIR && !value.is_empty()).then(|| PathBuf::from(value))
            })?;
            Some(ContainerSeen {
                id: line.id,
                name: line.names,
                working_dir: dir,
                image: line.image,
                state: line.state.filter(|state| !state.is_empty()),
            })
        })
        .collect()
}

/// One machine's compare: its read and the records that name it.
struct Machine<'a> {
    state: &'a HudState,
    host: &'a HostName,
    reality: &'a Reality,
    records: &'a [&'a SessionLogs],
    ended: &'a BTreeSet<Owner>,
    now_ms: u64,
}

/// Where a named thing goes.
enum Heading {
    Leftover(usize),
    Kept(u64),
    InUse,
}

/// What a machine's report gathers as it sorts what the machine holds.
struct Found {
    /// Where each record's things go.
    headings: BTreeMap<Owner, Heading>,
    leftovers: Vec<Leftover>,
    kept: Vec<KeptWorktree>,
    unnamed: Vec<Unnamed>,
    live: InUse,
    /// Each Jarvis-looking worktree and the record that names it: it names the processes
    /// and containers in it.
    roots: Vec<(PathBuf, Option<Owner>)>,
}

impl Found {
    /// The leftover at `at`.
    fn leftover(&mut self, at: usize) -> Option<&mut Leftover> {
        self.leftovers.get_mut(at)
    }
}

impl Machine<'_> {
    fn report(&self) -> MachineReport {
        let mut found = self.headings();
        self.sort_worktrees(&mut found);
        self.sort_rows(&mut found);
        self.sort_stages(&mut found);
        self.sort_procs(&mut found);
        self.sort_containers(&mut found);
        found.live.ports = self
            .reality
            .listening
            .iter()
            .map(|port| PortSeen {
                port: *port,
                item: self.item_on_port(*port),
                kind: if self.reality.qa_ports.contains(port) {
                    PortKind::QaServer
                } else {
                    PortKind::DevServer
                },
            })
            .collect();
        MachineReport::Known {
            leftovers: found.leftovers,
            kept: found.kept,
            unnamed: found.unnamed,
            live: found.live,
        }
    }

    /// Each record's heading: a leftover (listed even when the machine holds none of it), a
    /// worktree kept 14 days ago or more, or in use.
    fn headings(&self) -> Found {
        let mut found = Found {
            headings: BTreeMap::new(),
            leftovers: Vec::new(),
            kept: Vec::new(),
            unnamed: Vec::new(),
            live: InUse {
                rows_read: self.reality.rows_read,
                procs_read: self.reality.procs_read,
                docker: self.reality.docker,
                ..InUse::default()
            },
            roots: Vec::new(),
        };
        for record in self.records {
            let owner = owner_of(record);
            let heading = if self.ended.contains(&owner)
                && !self.cleaning_up(&record.item)
                && self.old_enough(record)
            {
                let reality = self.reality;
                // A worktree that was not read has its processes and containers unknown too.
                let worktree_read = holds_clone(reality, &record.repo);
                found.leftovers.push(Leftover {
                    owner: owner.clone(),
                    repo: record.repo.clone(),
                    ended_at: self.ended_at(&record.item),
                    worktree: None,
                    worktree_read,
                    rows: reality.rows_read.then(Vec::new),
                    stages: Vec::new(),
                    procs: (worktree_read && reality.procs_read).then(Vec::new),
                    containers: (worktree_read
                        && matches!(reality.docker, Docker::Read | Docker::Absent))
                    .then(Vec::new),
                });
                Heading::Leftover(found.leftovers.len() - 1)
            } else if let Some(days) = self.kept_days(record) {
                Heading::Kept(days)
            } else {
                Heading::InUse
            };
            found.headings.insert(owner, heading);
        }
        found
    }

    /// Each Jarvis-looking worktree, named or not.
    fn sort_worktrees(&self, found: &mut Found) {
        for worktree in &self.reality.worktrees {
            let Some(name) = worktree_name(worktree) else {
                continue;
            };
            let Some(owner) = self.worktree_owner(worktree, name) else {
                found.roots.push((worktree.path.clone(), None));
                found.unnamed.push(Unnamed::Worktree {
                    path: worktree.path.clone(),
                    bytes: worktree.bytes,
                });
                continue;
            };
            found
                .roots
                .push((worktree.path.clone(), Some(owner.clone())));
            let named = NamedWorktree {
                owner: owner.clone(),
                path: worktree.path.clone(),
                bytes: worktree.bytes,
            };
            match found.headings.get(&owner) {
                Some(Heading::Leftover(at)) => {
                    let at = *at;
                    if let Some(left) = found.leftover(at) {
                        left.worktree = Some(named);
                    }
                }
                Some(Heading::Kept(days)) => {
                    let days = *days;
                    found.kept.push(KeptWorktree {
                        worktree: named,
                        days,
                    });
                }
                _ => found.live.worktrees.push(named),
            }
        }
    }

    /// Each row: the record's, or a `gh-*` one no record names.
    fn sort_rows(&self, found: &mut Found) {
        for row in &self.reality.rows {
            match self.row_owner(row) {
                Some(owner) => match found.headings.get(&owner) {
                    Some(Heading::Leftover(at)) => {
                        let at = *at;
                        if let Some(rows) = found.leftover(at).and_then(|left| left.rows.as_mut()) {
                            rows.push(row.id.clone());
                        }
                    }
                    _ => found.live.sessions.push(NamedRow {
                        owner,
                        id: row.id.clone(),
                        state: row.state.clone(),
                    }),
                },
                None => {
                    if let Some(name) = row.name.as_ref().filter(|name| name.starts_with(NAME_LEAD))
                    {
                        found.unnamed.push(Unnamed::Row {
                            id: row.id.clone(),
                            name: name.clone(),
                            state: row.state.clone(),
                        });
                    }
                }
            }
        }
    }

    /// Each stage folder: a record's, or one no record names.
    fn sort_stages(&self, found: &mut Found) {
        for stage in &self.reality.stages {
            let owner = self
                .records
                .iter()
                .find(|record| record.stages.contains(&stage.folder))
                .map(|record| owner_of(record));
            match owner.as_ref().and_then(|owner| found.headings.get(owner)) {
                Some(Heading::Leftover(at)) => {
                    let at = *at;
                    if let Some(left) = found.leftover(at) {
                        left.stages.push(stage.clone());
                    }
                }
                Some(_) => {}
                None => found.unnamed.push(Unnamed::Stage(stage.clone())),
            }
        }
    }

    /// Each process in a Jarvis-looking worktree, named by the worktree's record.
    fn sort_procs(&self, found: &mut Found) {
        for proc in &self.reality.procs {
            let Some((root, owner)) = found
                .roots
                .iter()
                .find(|(root, _)| proc.root.starts_with(root))
                .cloned()
            else {
                continue;
            };
            let program = program_of(&proc.command);
            let Some(owner) = owner else {
                found.unnamed.push(Unnamed::Proc {
                    pid: proc.pid,
                    program,
                    root,
                });
                continue;
            };
            let named = NamedProc {
                owner: owner.clone(),
                pid: proc.pid,
                program,
            };
            match found.headings.get(&owner) {
                Some(Heading::Leftover(at)) => {
                    let at = *at;
                    if let Some(procs) = found.leftover(at).and_then(|left| left.procs.as_mut()) {
                        procs.push(named);
                    }
                }
                _ => found.live.procs.push(named),
            }
        }
    }

    /// Each container whose Compose folder is in a Jarvis-looking worktree, named by the
    /// worktree's record.
    fn sort_containers(&self, found: &mut Found) {
        for container in &self.reality.containers {
            let Some((root, owner)) = found
                .roots
                .iter()
                .find(|(root, _)| container.working_dir.starts_with(root))
                .cloned()
            else {
                continue;
            };
            let Some(owner) = owner else {
                found.unnamed.push(Unnamed::Container {
                    name: container.name.clone(),
                    root,
                });
                continue;
            };
            let named = NamedContainer {
                owner: owner.clone(),
                name: container.name.clone(),
                image: container.image.clone(),
                state: container.state.clone(),
            };
            match found.headings.get(&owner) {
                Some(Heading::Leftover(at)) => {
                    let at = *at;
                    if let Some(containers) =
                        found.leftover(at).and_then(|left| left.containers.as_mut())
                    {
                        containers.push(named);
                    }
                }
                _ => found.live.containers.push(named),
            }
        }
    }

    /// Whether `record` and its Item's newest line are older than [`SWEEP_MIN_AGE`]. The
    /// record keeps its first making across a new start (`made_by`), so the Item's newest line
    /// (its end, after any start) counts too: a start made minutes ago may still land a session.
    /// A record stored before schema 12 (no `made_at`) is from an earlier release, and an Item
    /// that left the state has no line: both are old enough.
    fn old_enough(&self, record: &SessionLogs) -> bool {
        let min = u64::try_from(SWEEP_MIN_AGE.as_millis()).unwrap_or(u64::MAX);
        let old = |at: u64| self.now_ms.saturating_sub(at) >= min;
        record.made_at.is_none_or(old) && self.ended_at(&record.item).is_none_or(old)
    }

    /// Whether Item `item` is in its clean up (Ruling R13): it runs, or waits for its card's
    /// answer, so what it names is in use.
    fn cleaning_up(&self, item: &ItemId) -> bool {
        self.state
            .items
            .get(item)
            .is_some_and(|item| item.step == Some(FlowStep::CleanUp))
    }

    /// The whole days since `record`'s keep, when its worktree was kept [`KEPT_DAYS`] ago or
    /// more and not cleaned up since.
    fn kept_days(&self, record: &SessionLogs) -> Option<u64> {
        if record.cleaned_at.is_some() {
            return None;
        }
        let days = self.now_ms.saturating_sub(record.kept_at?) / DAY_MILLIS;
        (days >= KEPT_DAYS).then_some(days)
    }

    /// When Item `item` ended: its newest history line; none when it left the state.
    fn ended_at(&self, item: &ItemId) -> Option<u64> {
        self.state
            .items
            .get(item)?
            .history
            .keys()
            .next_back()
            .copied()
    }

    /// The record of this machine that names `worktree` (`name` its folder's name): one of its
    /// clone's repository, by the folder's name or by its branch.
    fn worktree_owner(&self, worktree: &WorktreeSeen, name: &str) -> Option<Owner> {
        self.records
            .iter()
            .filter(|record| record.repo == worktree.repo)
            .find(|record| {
                record.name == name
                    || worktree.branch.as_deref().is_some_and(|branch| {
                        branch == format!("worktree-{}", record.name)
                            || record.branch.as_deref() == Some(branch)
                    })
            })
            .map(|record| owner_of(record))
    }

    /// The record of this machine that names `row`: by its job id, else (a start whose id never
    /// landed) by its name, in a clone of the record's repository.
    fn row_owner(&self, row: &AgentRow) -> Option<Owner> {
        let by_id = self
            .records
            .iter()
            .find(|record| record.ids.contains(&row.id));
        let by_name = || {
            let name = row.name.as_deref()?;
            let cwd = row.cwd.as_deref()?;
            self.records.iter().find(|record| {
                record.name == name
                    && self
                        .reality
                        .worktrees
                        .iter()
                        .any(|seen| seen.repo == record.repo && cwd.starts_with(&seen.clone))
            })
        };
        by_id.or_else(by_name).map(|record| owner_of(record))
    }

    /// The Item on this machine whose Worker's dev server port is `port`.
    fn item_on_port(&self, port: u16) -> Option<ItemId> {
        self.state
            .items
            .iter()
            .find(|(_, item)| {
                item.machine() == Some(self.host)
                    && item
                        .worker
                        .as_ref()
                        .is_some_and(|worker| worker.port == Some(port))
            })
            .map(|(id, _)| id.clone())
    }
}

/// The owner a record names.
fn owner_of(record: &SessionLogs) -> Owner {
    Owner {
        item: record.item.clone(),
        name: record.name.clone(),
    }
}

#[cfg(test)]
mod tests;
