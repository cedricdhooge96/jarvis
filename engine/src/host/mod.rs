//! Hosts, from the controller's side: the helper protocol, the launchers, one helper's
//! client, and [`Hosts`], the set that keeps each host connected.
//!
//! [`Hosts`] runs one supervisor task per host. It launches the helper, locks the version,
//! probes the tools, reads the logins and scans the clones, then reports the host `ok`.
//! When the helper exits, or a connect fails, the host is `unreachable` (or `out-of-date`)
//! and the supervisor retries on the schedule (`next_retry`: 5 s, 15 s, 60 s, then 300 s).
//! The count of failures in a row goes back to 0 only once a host stayed `ok` for a while
//! (`stable_after`), so a helper that dies right after it connects backs off too. Every
//! change goes out as a [`HostEvent`] on the channel `Hosts::new` is given; [`HostFacts`]
//! folds them into what the snapshot shows of a host.
//!
//! Each supervisor takes commands on a channel of its own: a rescan (a new probe, login read
//! and scan on the running helper, or a connect at once while the host is down), new
//! settings (the same, with the new path overrides and clone folders), and a login read
//! alone. A start asks a login read of a host whose `gh` is not logged in, and a rescan of
//! one that is unreachable, so it connects at once. [`Hosts::set`] takes a new list: a host
//! with the same name and kind keeps its helper, any other is started, and a host no longer
//! listed is stopped.
//!
//! [`Hosts::test`] runs a supervisor's connect and reads once, on a throwaway connection, against
//! a host that need not be listed: `host.test`, what Settings adds a host through.
//!
//! User-flow P5 Task 2: a host whose "agents may run here" is off (D4, only the local one stays
//! listed so) is still probed and scanned, but no work is placed on it: [`Hosts::clone_of`], a
//! rating's host with no machine of its own, the dev servers' machines and the GitHub token
//! (F5: the first ticked host in order whose `gh` is logged in) skip it. A WSL or ssh host
//! removed from the list (an untick) has its helper stopped and its one file deleted
//! (`wsl::remove_helper`, `ssh::remove_helper`, D3).

pub(crate) mod client;
mod helpers;
mod launcher;
pub mod protocol;
pub mod ssh;
mod test_steps;
pub mod wsl;

use std::collections::BTreeMap;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::process::Child;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};
use tokio::task::{AbortHandle, JoinHandle, JoinSet};
use tokio::time::Instant;

pub use client::{
    CommandExit, ExecEvent, ExecStream, HostClient, HostError, ServeExit, SignInEvent, SignInInput,
    SignInStream,
};
pub(crate) use client::{Connection, ServeCall};
pub use helpers::{HelpersDir, Installed, Target};
pub use launcher::{Launcher, is_owner, owner_of};
pub(crate) use wsl::HostCandidate;

use self::protocol::{Auth, Probe};
use self::wsl::WslError;
pub use crate::domain::clock_off;
use crate::domain::room::Room;
use crate::domain::tools::Tool;
use crate::domain::{
    CloneCandidate, GithubSignIn, HostConfig, HostKind, HostName, HostSettings, HostState,
    HostTools, RepoName, TestStep, TestStepName, Timestamp, accounts_disagree, next_retry,
};
use crate::domain::{clone_folder, remote_path};
use crate::helper::clones::{CloneEntry, CloneScan};
use crate::helper::probe::ToolOverrides;
use crate::store::{Clock, SystemClock};

/// How long the probe, the login read and the clone scan may take after `hello` before the
/// helper counts as not answering.
const SCAN_TIMEOUT: Duration = Duration::from_secs(60);

/// How long a Worker's call waits for a host that owes its first scan
/// ([`HostTokens::owes_a_scan`]): enough for a cold WSL. A host that never scans (a missing
/// distro, an ssh host that is off, a failing probe) must not hold a Worker for good.
pub const SCAN_OWED_WAIT: Duration = Duration::from_secs(120);

/// How long the helper may take over its whole `auth` reply before the logins count as not
/// read: well under [`SCAN_TIMEOUT`], so a hanging `gh auth status` leaves time for the scan.
/// When it passes, the request is cancelled and the helper kills its tool runs (30 s each,
/// `claude` then `gh`), so a slow but healthy reply after 20 s is not read, and the host's
/// logins stay as they were until the next start or Rescan reads them again (Ruling B-T1c).
const AUTH_TIMEOUT: Duration = Duration::from_secs(20);

/// How long a push waits before it reads its host's logins again after a read that did not
/// answer ([`HostTokens::before_a_push`]).
const LOGIN_RETRY: Duration = Duration::from_secs(2);

/// The tags of the pushes' login reads ([`HostTokens::before_a_push`]): each read its own.
static NEXT_LOGIN_TAG: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How long a host must stay `ok` before its count of failures in a row goes back to 0.
const STABLE_AFTER: Duration = Duration::from_secs(60);

/// A fact about one host, for the controller's actor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostEvent {
    /// The host's state changed.
    StateChanged(HostName, HostState),
    /// The host's tools were probed (boxed: a probe is several times the size of the other
    /// facts, more so on Windows, whose paths are larger).
    Probed(HostName, Box<Probe>),
    /// The host's logins were read.
    Authed(HostName, Auth),
    /// The host's clones were scanned: every clone, even one an earlier host holds too, and
    /// each clone folder with whether it is there.
    Scanned(HostName, CloneScan),
    /// The host's helper named its system in its `hello` (`std::env::consts::OS`): what its
    /// tool rows' commands to copy are for (user-flow P5, P5-C8).
    Greeted(HostName, String),
    /// The host's room was read (bounded resources, `work::room`): the free disk under its clone
    /// folders and its free memory, what a read left out carried from the last one
    /// (`Room::after`); none when a read failed or did not answer: its room is unknown.
    Roomed(HostName, Option<Room>),
}

impl HostEvent {
    /// The host the fact is about.
    #[must_use]
    pub(crate) fn host(&self) -> &HostName {
        match self {
            Self::StateChanged(name, _)
            | Self::Probed(name, _)
            | Self::Authed(name, _)
            | Self::Scanned(name, _)
            | Self::Greeted(name, _)
            | Self::Roomed(name, _) => name,
        }
    }
}

/// What the controller knows of one host while the engine runs: the [`HostEvent`]s so far,
/// folded. A live fact: never stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HostFacts {
    /// Where its connection is.
    pub state: HostState,
    /// The last probe, if one answered.
    pub probe: Option<Probe>,
    /// The last login read, if one answered.
    pub auth: Option<Auth>,
    /// The last scan; empty before the first.
    pub scan: CloneScan,
    /// Its helper's system, once a helper answered `hello`.
    pub os: Option<String>,
    /// Its room as last read (bounded resources, `work::room`); none before the first read.
    /// Kept while the host is down, as the probe is.
    pub room: Option<Room>,
}

impl Default for HostFacts {
    /// A host whose helper is starting: nothing known yet.
    fn default() -> Self {
        Self {
            state: HostState::Connecting,
            probe: None,
            auth: None,
            scan: CloneScan::default(),
            os: None,
            room: None,
        }
    }
}

impl HostFacts {
    /// Folds `event` in. A host keeps its last probe, logins and scan while it is down.
    pub(crate) fn apply(&mut self, event: HostEvent) {
        match event {
            HostEvent::StateChanged(_, state) => self.state = state,
            // The helper's clock moves at each probe and the snapshot never shows it: no change.
            HostEvent::Probed(_, probe) => {
                self.probe = Some(Probe {
                    now: None,
                    ..*probe
                });
            }
            HostEvent::Authed(_, auth) => self.auth = Some(auth),
            HostEvent::Scanned(_, scan) => self.scan = scan,
            HostEvent::Greeted(_, os) => self.os = Some(os),
            HostEvent::Roomed(_, room) => self.room = room,
        }
    }
}

/// How [`Hosts`] runs: defaults for the engine, seams for tests.
pub struct HostsOptions {
    /// The engine binary a `local` host runs as its helper; `None` is this binary.
    pub local_helper: Option<PathBuf>,
    /// The helper builds a `wsl` or `ssh` host whose helper is not this build takes its new one
    /// from (the shell's `serve --helpers-dir`); the default holds none, which leaves such a host
    /// out of date.
    pub helpers_dir: HelpersDir,
    /// The `ssh` an `ssh` host's helper is started through.
    pub ssh_program: PathBuf,
    /// The `wsl.exe` a `wsl` host's helper is started through and the distros are listed with
    /// ([`wsl::WSL_EXE`] but in a test, so no test boots the machine's own WSL).
    pub wsl_program: PathBuf,
    /// How long to wait before the next connect after the `n`-th failure in a row.
    pub retry: fn(u32) -> Duration,
    /// How long the probe, login read and scan may take after `hello` ([`SCAN_TIMEOUT`]).
    pub scan_timeout: Duration,
    /// How long the helper may take over its whole `auth` reply ([`AUTH_TIMEOUT`]).
    pub auth_timeout: Duration,
    /// How long a host stays `ok` before its failures in a row count from 0 again
    /// ([`STABLE_AFTER`]).
    pub stable_after: Duration,
    /// How long a Worker's call waits for a host's first scan ([`SCAN_OWED_WAIT`]).
    pub scan_owed_wait: Duration,
    /// Where `unreachable since` comes from.
    pub clock: Arc<dyn Clock>,
    /// The download base an install from Jarvis takes in place of the official addresses
    /// (`serve --install-base`, the fake installer's; user-flow P5): a debug seam, which a
    /// release helper refuses.
    pub install_base: Option<String>,
    /// Whose calls the helpers record and whose leftovers they stop (`owner_of` the data
    /// folder; `helper::pids`): each helper is started with `--owner <it>`. None (a test): no
    /// `--owner`, so a helper records and stops nothing.
    pub owner: Option<String>,
}

impl Default for HostsOptions {
    fn default() -> Self {
        Self {
            local_helper: None,
            helpers_dir: HelpersDir::default(),
            ssh_program: PathBuf::from("ssh"),
            wsl_program: PathBuf::from(wsl::WSL_EXE),
            retry: next_retry,
            scan_timeout: SCAN_TIMEOUT,
            auth_timeout: AUTH_TIMEOUT,
            stable_after: STABLE_AFTER,
            scan_owed_wait: SCAN_OWED_WAIT,
            clock: Arc::new(SystemClock),
            install_base: None,
            owner: None,
        }
    }
}

/// What a supervisor is asked to do besides keeping its host connected.
#[derive(Debug)]
enum Command {
    /// Probe, read the logins and scan again; connect at once while the host is down.
    Rescan,
    /// New settings (path overrides, clone folders, a QA address): as a rescan, with them.
    Settings(HostSettings),
    /// Read the logins again, nothing else; a tag asks for its answer in
    /// `Slot::login_answers` (a push's read, P5-C7), so a read already in flight is never taken
    /// for it.
    Logins(Option<u64>),
}

/// One host as the set holds it: its supervisor, its client while connected, and its last
/// scan.
struct Slot {
    config: HostConfig,
    /// Which supervisor of this name is the current one: a stopped one finds no slot of its
    /// epoch and so changes nothing.
    epoch: u64,
    commands: mpsc::UnboundedSender<Command>,
    supervisor: AbortHandle,
    client: Option<HostClient>,
    clones: Vec<CloneEntry>,
    /// The clone folders its last scan found (the settings' folders, or the helper's usual ones
    /// when none is set): where its room's disks are read (bounded resources).
    roots: Vec<PathBuf>,
    /// Whether a scan answered yet; its clones count from then on, even while the host is down.
    scanned: bool,
    /// The last state the supervisor reported.
    state: HostState,
    /// The last login read; kept while the host is down.
    auth: Option<Auth>,
    /// The last probe; kept while the host is down. A rating's tools come from it.
    probe: Option<Probe>,
    /// Whether a login read is owed: from the slot's start, and from a start's
    /// [`HostTokens::reread_logins`], until a read answers or fails.
    logins_owed: bool,
    /// The answers to tagged login reads (a push's, P5-C7): each tag with whether the read
    /// answered. Its waiter takes its own.
    login_answers: Vec<(u64, bool)>,
}

impl Slot {
    /// "Agents may run here" (D4): off, no work is placed on the host and its `gh` is no
    /// GitHub token's; its helper still probes and scans (a look).
    fn ticked(&self) -> bool {
        self.config.settings.agents
    }

    fn gh_logged_in(&self) -> bool {
        self.auth.as_ref().is_some_and(|auth| auth.gh.logged_in)
    }

    /// Down: `unreachable` or `out of date`.
    fn is_down(&self) -> bool {
        matches!(
            self.state,
            HostState::Unreachable { .. } | HostState::OutOfDate { .. }
        )
    }

    /// Whether the host is `unreachable` with a `gh` login it kept and its supervisor still
    /// retrying: it is coming back, unlike an `out of date` one.
    fn is_retrying_logged_in(&self) -> bool {
        matches!(self.state, HostState::Unreachable { .. })
            && self.gh_logged_in()
            && !self.supervisor.is_finished()
    }

    /// Where the host is on the way to a GitHub token, for [`HostTokens::logged_in`].
    fn login(&self) -> Login {
        if !self.ticked() {
            Login::Out
        } else if self.client.is_some() && self.gh_logged_in() {
            Login::Ready
        } else if self.is_retrying_logged_in() {
            Login::Settling
        } else if self.is_down() || !(self.logins_owed || self.gh_logged_in()) {
            Login::Out
        } else {
            // Connecting, or logged in with its scan still going.
            Login::Settling
        }
    }
}

/// Where one host is on the way to a GitHub token.
enum Login {
    /// Connected, with its `gh` logged in.
    Ready,
    /// Not yet: its logins are still to be read, it is logged in and still connecting, or it
    /// was logged in and is retrying.
    Settling,
    /// Out of date, down without a kept login, or its `gh` is not logged in.
    Out,
}

type Slots = Arc<Mutex<Vec<Slot>>>;

/// Starts `command` on tokio's blocking pool: every process the controller starts goes through
/// here (a source scan holds it). On Windows the standard library holds one lock over each
/// `CreateProcessW` (`CREATE_PROCESS_LOCK`, so a child inherits only its own handles), and the
/// first start of a build the machine has not seen yet takes seconds there (the engine's own, as
/// the local helper, after each new build; an antivirus scan, as far as measured). On the
/// runtime's one thread that wait held every other task, stdin's requests and stdout's frames
/// too: a `wsl.exe` start queued behind the helper's held the `hello` reply.
///
/// # Errors
/// The start's own, or [`io::Error::other`] when the blocking task did not run to its end.
pub(crate) async fn spawn(mut command: tokio::process::Command) -> io::Result<Child> {
    tokio::task::spawn_blocking(move || command.spawn())
        .await
        .map_err(io::Error::other)?
}

fn lock(slots: &Slots) -> MutexGuard<'_, Vec<Slot>> {
    // Each step under the lock is one assignment, so a panic leaves the list whole.
    slots.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The controller's hosts, in the user's order. Dropping it stops the supervisors, which
/// closes each helper's stdin.
pub struct Hosts {
    slots: Slots,
    context: Arc<Context>,
    supervisors: JoinSet<()>,
    runtime: Handle,
    next_epoch: u64,
    /// The helper deletes of removed WSL or ssh hosts still running, each with its kind: a
    /// re-tick of the same kind waits for its delete first (M2).
    deletes: Vec<(HostKind, JoinHandle<()>)>,
}

impl Hosts {
    /// Starts a supervisor for each host of `configs`, sending its [`HostEvent`]s on `tx`.
    /// Must be called inside a Tokio runtime with time and I/O enabled.
    ///
    /// # Panics
    /// Outside a Tokio runtime.
    #[must_use]
    pub fn new(configs: Vec<HostConfig>, tx: mpsc::Sender<HostEvent>) -> Self {
        Self::with_options(configs, tx, HostsOptions::default())
    }

    /// As [`Hosts::new`], with `options` in place of the defaults.
    ///
    /// # Panics
    /// Outside a Tokio runtime.
    #[must_use]
    pub fn with_options(
        configs: Vec<HostConfig>,
        tx: mpsc::Sender<HostEvent>,
        options: HostsOptions,
    ) -> Self {
        let slots: Slots = Arc::new(Mutex::new(Vec::new()));
        let (changed, _) = watch::channel(());
        let context = Arc::new(Context {
            slots: Arc::clone(&slots),
            tx,
            options: Arc::new(options),
            changed,
        });
        let mut hosts = Self {
            slots,
            context,
            supervisors: JoinSet::new(),
            runtime: Handle::current(),
            next_epoch: 0,
            deletes: Vec::new(),
        };
        hosts.set(configs);
        hosts
    }

    /// Takes `configs` as the new list. A host with the same name and kind as before keeps
    /// its helper (new settings make it probe and scan again); any other is started, and a
    /// host no longer listed is stopped. A new order alone restarts nothing. Callable from a
    /// blocking thread: it only spawns and aborts tasks.
    pub fn set(&mut self, configs: Vec<HostConfig>) {
        // Supervisors that ended (a stopped host's) leave their results here.
        while self.supervisors.try_join_next().is_some() {}
        let slots = Arc::clone(&self.slots);
        let mut slots = lock(&slots);
        let mut old = std::mem::take(&mut *slots);
        let kinds: Vec<HostKind> = configs.iter().map(|config| config.kind.clone()).collect();
        for config in configs {
            let kept = old
                .iter()
                .position(|slot| slot.config.keeps_helper(&config))
                .map(|index| old.swap_remove(index));
            let slot = match kept {
                Some(mut slot) => {
                    if slot.config.settings != config.settings {
                        // A send fails only when the supervisor ended: nothing is left to take it.
                        let _ = slot
                            .commands
                            .send(Command::Settings(config.settings.clone()));
                    }
                    slot.config = config;
                    slot
                }
                None => self.start(config),
            };
            slots.push(slot);
        }
        for slot in old {
            tracing::info!(host = %slot.config.name, "host stopped");
            slot.supervisor.abort();
            // D3, P5-R2: a WSL or ssh machine gone from the list (an untick removes it) has its
            // helper's one file deleted, unless the list still holds the same distro or alias
            // (a rename starts a new slot on the same file).
            if !kinds.contains(&slot.config.kind) {
                self.remove_helper(&slot.config.kind);
            }
        }
        drop(slots);
        // A removed host says nothing more, so a wait on the slots must look again now.
        self.context.changed.send_replace(());
    }

    /// Asks `host` to probe, scan and read its logins again (to connect at once, while it is
    /// down). The results come as [`HostEvent`]s. `false` when no host has that name.
    #[must_use]
    pub fn rescan(&self, host: &HostName) -> bool {
        lock(&self.slots)
            .iter()
            .find(|slot| slot.config.name == *host)
            .map(|slot| {
                let _ = slot.commands.send(Command::Rescan);
            })
            .is_some()
    }

    /// The host and folder of `repo`'s clone: the first host in order that holds one, and
    /// that host's first clone of it in scan order. A host keeps its last scan while it is
    /// unreachable, so its clones still count.
    #[must_use]
    pub fn clone_of(&self, repo: &RepoName) -> Option<(HostName, PathBuf)> {
        clone_in(&self.slots, repo)
    }

    /// Every clone of every host: the hosts in order, each host's in scan order, from its
    /// last scan (kept while it is down). The same clones [`Hosts::clone_of`] and a rating's
    /// host read, so a request is judged against the clones it is rated in.
    #[must_use]
    pub fn clones(&self) -> Vec<CloneEntry> {
        lock(&self.slots)
            .iter()
            .flat_map(|slot| slot.clones.iter().cloned())
            .collect()
    }

    /// [`Hosts::clones`] as the domain reads them: each one's repository and folder name.
    #[must_use]
    pub(crate) fn clone_candidates(&self) -> Vec<CloneCandidate> {
        candidates_in(&self.slots)
    }

    /// The client of `host`, while it is `ok`.
    #[must_use]
    pub fn client(&self, host: &HostName) -> Option<HostClient> {
        lock(&self.slots)
            .iter()
            .find(|slot| slot.config.name == *host)
            .and_then(|slot| slot.client.clone())
    }

    /// Starts an install of `tool` on `host` (user-flow P5, D6), from [`HostsOptions::install_base`]
    /// when set; none while `host` has no client. Dropping the stream cancels it.
    #[must_use]
    pub fn install(&self, host: &HostName, tool: Tool) -> Option<ExecStream> {
        let base = self.context.options.install_base.clone();
        self.client(host).map(|client| client.install(tool, base))
    }

    /// Starts a sign-in of `tool` on `host` (user-flow P5, D7); none while `host` has no
    /// client. Dropping the stream cancels it.
    #[must_use]
    pub fn sign_in(&self, host: &HostName, tool: Tool) -> Option<SignInStream> {
        self.client(host).map(|client| client.sign_in(tool))
    }

    /// A test connection to a host of `kind` with `settings`, which need not be listed: the steps
    /// it came to, in order. The future owns all it needs, for the caller to spawn: it may take
    /// the launcher's `hello` timeout plus the scan timeout, more when it installs the helper. It
    /// changes no slot and sends no [`HostEvent`], and it ignores a supervisor's upload hold: the
    /// user asked for this one. Two tests run apart, and a test may run beside the host's own
    /// supervisor.
    pub fn test(
        &self,
        kind: HostKind,
        settings: HostSettings,
    ) -> impl Future<Output = Vec<TestStep>> + Send + 'static {
        let options = Arc::clone(&self.context.options);
        async move { test_steps::run(&kind, &settings, &options).await }
    }

    /// The `wsl.exe` the WSL distros are listed with ([`HostsOptions::wsl_program`]).
    #[must_use]
    pub fn wsl_program(&self) -> &Path {
        &self.context.options.wsl_program
    }

    /// The hosts as a GitHub token source, for the controller's GitHub client: it sees the
    /// list as it is when asked, after any [`Hosts::set`].
    #[must_use]
    pub fn tokens(&self) -> HostTokens {
        HostTokens {
            slots: Arc::clone(&self.slots),
            changed: self.context.changed.subscribe(),
            scan_owed_wait: self.context.options.scan_owed_wait,
            ssh_program: self.context.options.ssh_program.clone(),
        }
    }

    /// Deletes the helper's file of a WSL or ssh machine of `kind`, on a task of its own: the
    /// list changes at once, the delete follows. Kept in [`Hosts::deletes`] until a re-tick of
    /// the same kind takes it.
    fn remove_helper(&mut self, kind: &HostKind) {
        let options = Arc::clone(&self.context.options);
        let delete = match kind.clone() {
            HostKind::Local => return,
            HostKind::Wsl { distro } => self.runtime.spawn(async move {
                wsl::remove_helper(&options.wsl_program, &distro).await;
            }),
            HostKind::Ssh { alias } => self.runtime.spawn(async move {
                ssh::remove_helper(&options.ssh_program, &alias).await;
            }),
        };
        self.deletes.retain(|(_, delete)| !delete.is_finished());
        self.deletes.push((kind.clone(), delete));
    }

    /// The delete of a helper of `kind` still running, taken out of [`Hosts::deletes`].
    fn pending_delete(&mut self, kind: &HostKind) -> Option<JoinHandle<()>> {
        let at = self.deletes.iter().position(|(of, _)| of == kind)?;
        Some(self.deletes.swap_remove(at).1)
    }

    /// A new slot for `config`, with its supervisor started.
    fn start(&mut self, config: HostConfig) -> Slot {
        let epoch = self.next_epoch;
        self.next_epoch += 1;
        let (commands, received) = mpsc::unbounded_channel();
        let supervisor = Supervisor {
            config: config.clone(),
            epoch,
            commands: received,
            context: Arc::clone(&self.context),
            last: None,
            upload_held: false,
            delete_first: self.pending_delete(&config.kind),
        };
        // The caller holds the slots' lock, so the supervisor finds its slot once it runs.
        let supervisor = self.supervisors.spawn_on(supervisor.run(), &self.runtime);
        Slot {
            config,
            epoch,
            commands,
            supervisor,
            client: None,
            clones: Vec::new(),
            roots: Vec::new(),
            scanned: false,
            state: HostState::Connecting,
            auth: None,
            probe: None,
            logins_owed: true,
            login_answers: Vec::new(),
        }
    }
}

/// Every clone of every slot, the hosts in order, as the domain reads them.
fn candidates_in(slots: &Slots) -> Vec<CloneCandidate> {
    lock(slots)
        .iter()
        .flat_map(|slot| slot.clones.iter().map(|clone| (&slot.config.name, clone)))
        .map(|(host, clone)| CloneCandidate {
            host: host.clone(),
            repo: clone.repo.clone(),
            folder: clone
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
        })
        .collect()
}

fn clone_in(slots: &Slots, repo: &RepoName) -> Option<(HostName, PathBuf)> {
    lock(slots)
        .iter()
        .filter(|slot| slot.ticked())
        .find_map(|slot| {
            slot.clones
                .iter()
                .find(|clone| clone.repo == *repo)
                .map(|clone| (slot.config.name.clone(), clone.path.clone()))
        })
}

/// Where a rating runs ([`HostTokens::rating_host`]).
#[derive(Debug, Clone)]
pub(crate) enum RatingHost {
    /// The host of the clone is connected.
    Ready {
        /// The host.
        host: HostName,
        /// The clone on it.
        clone: PathBuf,
        /// Its live client.
        client: HostClient,
        /// Its tools, as its last probe found them (boxed: they are most of the variant's size).
        tools: Box<HostTools>,
    },
    /// The host of the clone is down (or its helper just went): the rating waits for it.
    Down {
        /// The host.
        host: HostName,
    },
    /// The host of the clone is connected, but cannot rate: its probe found no `claude` or
    /// no home folder. The rating fails with `reason`, without a call; a read that needs no
    /// `claude` (the setup read's files) still runs in `clone` through `client`.
    Unfit {
        /// Why, for the Item's `next`.
        reason: String,
        /// The clone on it.
        clone: PathBuf,
        /// Its live client.
        client: HostClient,
    },
    /// No host holds a clone of the repository.
    NoClone,
}

/// The machine and clone a repository's trust and Setup are read on (review I3): under `All`
/// the first of `held` (each machine in host order, whether it is ticked, and its clone of the
/// repository) that holds one, as before; under an `Order` the first of the Tie's machines,
/// in its order, that is ticked and holds one. None when none does.
#[must_use]
pub(crate) fn tied_pick(
    tie: &crate::domain::repo_setup::MachineTie,
    held: &[(HostName, bool, Option<PathBuf>)],
) -> Option<(HostName, PathBuf)> {
    use crate::domain::repo_setup::MachineTie;
    let held_by = |(host, ticked, clone): &(HostName, bool, Option<PathBuf>)| {
        (*ticked).then(|| Some((host.clone(), clone.clone()?)))?
    };
    match tie {
        MachineTie::All => held.iter().find_map(held_by),
        MachineTie::Order(names) => names.iter().find_map(|name| {
            held.iter()
                .find(|(host, _, _)| host == name)
                .and_then(held_by)
        }),
    }
}

/// The clone folder a clone goes into on a machine of kind `kind` (D11): its first clone folder
/// the helper accepts (under the home folder and under no hidden folder of it; final review
/// Minor 3) that is not the home folder itself (P5-R23: a fresh machine's scan roots end with
/// the home folder, and a clone never goes loose into it; the home folder stays a scan root),
/// else `<home>/Repositories`; none with no home. A clone folder outside the home stays a scan
/// root. The local machine's paths are the controller's own (`domain::clone_folder`); a WSL or
/// ssh machine's are POSIX strings joined with `/` (`domain::remote_path`, P5-R38), whatever the
/// controller's system: a `PathBuf` only carries that string into the frame. The golden cases:
/// `fixtures/clone-folder-cases.json`.
#[must_use]
pub(crate) fn clone_root(
    kind: &HostKind,
    roots: &[PathBuf],
    home: Option<&Path>,
) -> Option<PathBuf> {
    let home = home?;
    if matches!(kind, HostKind::Local) {
        return roots
            .iter()
            .find(|root| root.as_path() != home && clone_folder::refusal(root, home).is_none())
            .cloned()
            .or_else(|| Some(home.join("Repositories")));
    }
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let roots: Vec<String> = roots.iter().map(|root| text(root)).collect();
    let roots: Vec<&str> = roots.iter().map(String::as_str).collect();
    Some(PathBuf::from(remote_path::clone_root(&roots, &text(home))))
}

/// Why a call found no clone ([`RatingHost::NoClone`]): on the Item's machine `preferred`, "the
/// clone is no longer on <host>" (P3 Task 7: an Item's step never moves to another machine); with
/// none, "no host holds a clone".
#[must_use]
pub(crate) fn no_clone_reason(preferred: Option<&HostName>) -> String {
    preferred.map_or_else(
        || "no host holds a clone".to_owned(),
        |host| format!("the clone is no longer on {host}"),
    )
}

/// One ticked machine as [`gh_missing_line`] reads it: its name, whether it is the local
/// machine, and whether its last probe found `gh` (none before its first probe).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GhSeen {
    pub(crate) name: HostName,
    pub(crate) local: bool,
    pub(crate) found: Option<bool>,
}

/// What every [`gh_missing_line`] starts with.
pub(crate) const GH_MISSING: &str = "gh was not found on";

/// Why no `gh` gives a token, when the cause is that no ticked machine has one (issue #24):
/// some ticked machine was probed, and no probed one found `gh`. "this machine's PATH" when
/// that is the local machine alone, else the machines by name. None otherwise: a `gh` that was
/// found and is not logged in is the login's cause, and a machine not probed yet says nothing.
#[must_use]
pub(crate) fn gh_missing_line(ticked: &[GhSeen]) -> Option<String> {
    let probed: Vec<&GhSeen> = ticked.iter().filter(|seen| seen.found.is_some()).collect();
    if probed.is_empty() || probed.iter().any(|seen| seen.found == Some(true)) {
        return None;
    }
    let place = match probed.as_slice() {
        [only] if only.local => "this machine's PATH".to_owned(),
        _ => {
            let names: Vec<&str> = probed.iter().map(|seen| seen.name.as_str()).collect();
            format!("the PATH of {}", names.join(", "))
        }
    };
    Some(format!(
        "{GH_MISSING} {place}: install it in Settings, Machines, or set its gh path there, then \
         Rescan"
    ))
}

/// The hosts as a Run reads them, from outside the actor that owns [`Hosts`]: where the
/// GitHub client gets its token (`gh auth token` on the first host in order whose `gh` is
/// logged in and that is connected, `crate::github::TokenSource`), that host's login, and
/// where each repository's clone is. It sees the list as it is when asked.
#[derive(Clone)]
pub struct HostTokens {
    slots: Slots,
    /// Bumped on every change to a slot, so a wait for the scans sleeps until one.
    changed: watch::Receiver<()>,
    /// How long a Worker's call waits for a host's first scan.
    scan_owed_wait: Duration,
    /// The `ssh` an `ssh` host's helper is started through, and a QA tunnel to it.
    ssh_program: PathBuf,
}

impl HostTokens {
    /// The `ssh` a QA tunnel runs through ([`HostsOptions::ssh_program`]).
    #[must_use]
    pub(crate) fn ssh_program(&self) -> &Path {
        &self.ssh_program
    }

    /// The first host in order whose `gh` is logged in, while it is connected, and its client.
    #[must_use]
    pub(crate) fn github_host(&self) -> Option<(HostName, HostClient)> {
        lock(&self.slots)
            .iter()
            .filter(|slot| slot.ticked())
            .find_map(|slot| {
                let client = slot.client.clone().filter(|_| slot.gh_logged_in())?;
                Some((slot.config.name.clone(), client))
            })
    }

    /// Why no host's `gh` is logged in, when it is that no ticked host's last probe found `gh`
    /// ([`gh_missing_line`], issue #24).
    #[must_use]
    pub(crate) fn gh_missing(&self) -> Option<String> {
        let seen: Vec<GhSeen> = lock(&self.slots)
            .iter()
            .filter(|slot| slot.ticked())
            .map(|slot| GhSeen {
                name: slot.config.name.clone(),
                local: matches!(slot.config.kind, HostKind::Local),
                found: slot.probe.as_ref().map(|probe| probe.gh.is_some()),
            })
            .collect();
        gh_missing_line(&seen)
    }

    /// The name of the token's host now ([`HostTokens::github_host`]): the first ticked host in
    /// order whose `gh` is logged in and that is connected.
    #[must_use]
    pub fn token_host(&self) -> Option<HostName> {
        self.github_host().map(|(host, _)| host)
    }

    /// Why no GitHub token is given and no write goes out now (P5-C7): the ticked hosts' `gh`
    /// logins disagree (`domain::accounts_disagree`), the line naming them. A host keeps its
    /// last login read while it is down, so it still counts.
    #[must_use]
    pub(crate) fn accounts_line(&self) -> Option<String> {
        let sign_ins: Vec<GithubSignIn> = lock(&self.slots)
            .iter()
            .map(|slot| GithubSignIn {
                name: slot.config.name.clone(),
                ticked: slot.ticked(),
                login: slot
                    .auth
                    .as_ref()
                    .filter(|auth| auth.gh.logged_in)
                    .and_then(|auth| auth.gh.login.clone()),
            })
            .collect();
        accounts_disagree(&sign_ins)
    }

    /// Waits until the ticked hosts are on one GitHub account again (P5-C7): a write's and a
    /// push's wait. At once while they are; looks again at each change to a host (a login
    /// read, a host removed or unticked). Never ends while they disagree and the hosts last.
    pub async fn until_one_account(&self) {
        let _ = self
            .wait(|| self.accounts_line().is_none().then_some(()))
            .await;
    }

    /// Reads host `host`'s logins again, even while its `gh` is logged in, and waits for that
    /// read's own answer (a tagged request: a read already in flight is not it), at most
    /// [`SCAN_TIMEOUT`]: so a `gh auth switch` there is seen (P5-C7, N2). Whether it answered:
    /// false when the read failed or timed out, or the host is not connected or gone.
    async fn read_logins_of(&self, host: &HostName) -> bool {
        let tag = NEXT_LOGIN_TAG.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let asked = lock(&self.slots)
            .iter_mut()
            .find(|slot| slot.config.name == *host && slot.client.is_some())
            .is_some_and(|slot| {
                let sent = slot.commands.send(Command::Logins(Some(tag))).is_ok();
                slot.logins_owed |= sent;
                sent
            });
        if !asked {
            return false;
        }
        let answer = || {
            let mut slots = lock(&self.slots);
            let Some(slot) = slots.iter_mut().find(|slot| slot.config.name == *host) else {
                return Some(false);
            };
            if let Some(at) = slot.login_answers.iter().position(|(of, _)| *of == tag) {
                return Some(slot.login_answers.swap_remove(at).1);
            }
            slot.client.is_none().then_some(false)
        };
        let answered = tokio::time::timeout(SCAN_TIMEOUT, self.wait(answer)).await;
        matches!(answered, Ok(Some(true)))
    }

    /// What a `git push` from host `host` waits for, directly before it runs (P5-C7, N1, N2):
    /// that host's logins read again, then one GitHub account on the ticked hosts
    /// ([`HostTokens::until_one_account`]). A push goes out with that host's own credentials,
    /// so its login now, not its login at the start, is what must agree. A read that fails or
    /// times out holds the push ("Could not read <host>'s GitHub login: the push waits") and is
    /// tried again after [`LOGIN_RETRY`]: a push never goes out on a login it could not read.
    pub async fn before_a_push(&self, host: &HostName) {
        loop {
            if self.read_logins_of(host).await {
                break;
            }
            tracing::warn!(%host, "Could not read {host}'s GitHub login: the push waits");
            tokio::time::sleep(LOGIN_RETRY).await;
        }
        if let Some(line) = self.accounts_line() {
            tracing::info!(%host, %line, "a push waits for one account");
        }
        self.until_one_account().await;
    }

    /// The GitHub login of the token's host ([`HostTokens::github_host`]): who "me" is for
    /// the Class table. `None` while no host is logged in, or when `gh` names no account.
    #[must_use]
    pub(crate) fn github_login(&self) -> Option<String> {
        let slots = lock(&self.slots);
        let host = slots
            .iter()
            .find(|slot| slot.ticked() && slot.client.is_some() && slot.gh_logged_in())?;
        host.auth.as_ref()?.gh.login.clone()
    }

    /// As [`Hosts::clone_of`].
    #[must_use]
    pub fn clone_of(&self, repo: &RepoName) -> Option<(HostName, PathBuf)> {
        clone_in(&self.slots, repo)
    }

    /// As [`Hosts::clone_candidates`]: what the board read classifies against.
    #[must_use]
    pub(crate) fn clone_candidates(&self) -> Vec<CloneCandidate> {
        candidates_in(&self.slots)
    }

    /// The machine and clone `repo`'s trust and Setup are read on under `tie` ([`tied_pick`],
    /// review I3): under an `Order` the Tie's first ticked machine that holds one.
    #[must_use]
    pub(crate) fn tied_clone(
        &self,
        repo: &RepoName,
        tie: &crate::domain::repo_setup::MachineTie,
    ) -> Option<(HostName, PathBuf)> {
        let held: Vec<(HostName, bool, Option<PathBuf>)> = lock(&self.slots)
            .iter()
            .map(|slot| {
                let clone = slot
                    .clones
                    .iter()
                    .find(|clone| clone.repo == *repo)
                    .map(|clone| clone.path.clone());
                (slot.config.name.clone(), slot.ticked(), clone)
            })
            .collect();
        tied_pick(tie, &held)
    }

    /// [`Self::rating_host`] under `tie` (review I3): `All` as before; an `Order` on its first
    /// ticked machine that holds the clone ([`Self::tied_clone`]), [`RatingHost::NoClone`] when
    /// none does.
    #[must_use]
    pub(crate) fn rating_host_tied(
        &self,
        repo: &RepoName,
        tie: &crate::domain::repo_setup::MachineTie,
    ) -> RatingHost {
        if *tie == crate::domain::repo_setup::MachineTie::All {
            return self.rating_host(repo);
        }
        match self.tied_clone(repo, tie) {
            Some((host, _)) => self.rating_host_on(repo, Some(&host)),
            None => RatingHost::NoClone,
        }
    }

    /// Where a clone of a repository goes on machine `host` (user-flow P5, D11): its live
    /// client, the clone folder ([`clone_root`]) and the machine's clone folders as set (what
    /// a scan after the clone reads). Why not: an unknown or unticked machine (nothing changes
    /// on a machine that is not ticked), one that is down, or one that reported no home folder.
    ///
    /// # Errors
    /// The reason, in words.
    pub(crate) fn clone_place(
        &self,
        host: &HostName,
    ) -> Result<(HostClient, PathBuf, Vec<PathBuf>), String> {
        let slots = lock(&self.slots);
        let Some(slot) = slots.iter().find(|slot| slot.config.name == *host) else {
            return Err(format!("no machine is named {host}"));
        };
        if !slot.ticked() {
            return Err(format!("agents may not run on {host}"));
        }
        let Some(client) = slot.client.clone().filter(|client| !client.is_closed()) else {
            return Err(format!("{host} is down"));
        };
        let home = slot.probe.as_ref().and_then(|probe| probe.home.as_deref());
        let root = clone_root(&slot.config.kind, &slot.config.settings.clone_roots, home)
            .ok_or_else(|| format!("{host} reported no home folder"))?;
        Ok((client, root, slot.config.settings.clone_roots.clone()))
    }

    /// Each host's settings, in order: where `work::places` reads each machine's builds at once
    /// and model calls at once (bounded resources).
    #[must_use]
    pub(crate) fn settings(&self) -> Vec<(HostName, HostSettings)> {
        lock(&self.slots)
            .iter()
            .map(|slot| (slot.config.name.clone(), slot.config.settings.clone()))
            .collect()
    }

    /// Each connected host, in order, with its live client and the clone folders its last scan
    /// found: where `work::room` reads the room (bounded resources). A host down, closed or not
    /// scanned yet is left out: its room is unknown.
    #[must_use]
    pub(crate) fn room_targets(&self) -> Vec<(HostName, HostClient, Vec<PathBuf>)> {
        lock(&self.slots)
            .iter()
            .filter(|slot| slot.scanned)
            .filter_map(|slot| {
                let client = slot.client.clone().filter(|client| !client.is_closed())?;
                Some((slot.config.name.clone(), client, slot.roots.clone()))
            })
            .collect()
    }

    /// Each repository's clone on host `host`, from its last scan (the first of a
    /// repository's clones there): how a reconcile matches a row's cwd (Task 14). Empty for an
    /// unknown host.
    #[must_use]
    pub(crate) fn clones_on(&self, host: &HostName) -> BTreeMap<RepoName, PathBuf> {
        let slots = lock(&self.slots);
        let mut clones = BTreeMap::new();
        if let Some(slot) = slots.iter().find(|slot| slot.config.name == *host) {
            for clone in &slot.clones {
                clones
                    .entry(clone.repo.clone())
                    .or_insert_with(|| clone.path.clone());
            }
        }
        clones
    }

    /// Every clone of host `host`'s last scan, with its repository, in the scan's order: where
    /// the sweep lists the worktrees (bounded resources, `work::sweep`), in each clone of a
    /// repository, not only the first. Empty for an unknown host.
    #[must_use]
    pub(crate) fn every_clone_on(&self, host: &HostName) -> Vec<(RepoName, PathBuf)> {
        lock(&self.slots)
            .iter()
            .find(|slot| slot.config.name == *host)
            .map(|slot| {
                slot.clones
                    .iter()
                    .map(|clone| (clone.repo.clone(), clone.path.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The live client of host `host` and a clone of its last scan to run a call in: the
    /// clone of the first of `repos` it holds, else its first clone. None while the host is
    /// down, closed, unknown or holds no clone. The agents poll reads a Worker's host by its
    /// stored name (Task 12 review), not by where a rating of its repository would run now.
    #[must_use]
    pub(crate) fn host_with_clone(
        &self,
        host: &HostName,
        repos: &[&RepoName],
    ) -> Option<(HostClient, PathBuf)> {
        let slots = lock(&self.slots);
        let slot = slots.iter().find(|slot| slot.config.name == *host)?;
        let client = slot.client.clone().filter(|client| !client.is_closed())?;
        let clone = repos
            .iter()
            .find_map(|repo| slot.clones.iter().find(|clone| clone.repo == **repo))
            .or_else(|| slot.clones.first())?;
        Some((client, clone.path.clone()))
    }

    /// The `claude` config folder of host `host`, as its last probe found it (`Probe::config`:
    /// `$CLAUDE_CONFIG_DIR`, else `<home>/.claude`): where a job's state is
    /// (`<config>/jobs/<id>/state.json`, F8). None for an unknown host or one not probed yet.
    #[must_use]
    pub(crate) fn claude_config(&self, host: &HostName) -> Option<PathBuf> {
        let slots = lock(&self.slots);
        let slot = slots.iter().find(|slot| slot.config.name == *host)?;
        slot.probe.as_ref()?.config.clone()
    }

    /// Where a rating of `repo` runs: the host of its clone ([`HostTokens::clone_of`]), with
    /// its live client and the tools its last probe found. A host whose helper is gone, its
    /// client closed while the supervisor has not dropped it yet included, is
    /// [`RatingHost::Down`]: a rating waits for it ([`HostTokens::changed`]) and never gets a
    /// dead connection.
    #[must_use]
    pub(crate) fn rating_host(&self, repo: &RepoName) -> RatingHost {
        self.rating_host_on(repo, None)
    }

    /// [`Self::rating_host`] on the Item's machine `preferred` (`Item::machine`, P3 Task 7: where
    /// its start was sent, or its start card's choice), never on another: while `preferred` has
    /// not scanned yet it is [`RatingHost::Down`] (the caller waits for its scan, as for a host
    /// that is down), and when it scanned without the clone, or is gone from the list,
    /// [`RatingHost::NoClone`] ([`no_clone_reason`] says "the clone is no longer on <host>").
    /// With no `preferred`, the first machine that holds a clone (a rating, a setup read).
    #[must_use]
    pub(crate) fn rating_host_on(
        &self,
        repo: &RepoName,
        preferred: Option<&HostName>,
    ) -> RatingHost {
        let slots = lock(&self.slots);
        let clone_on = |slot: &&Slot| {
            slot.clones
                .iter()
                .find(|clone| clone.repo == *repo)
                .map(|clone| clone.path.clone())
        };
        let held = match preferred {
            Some(host) => {
                let Some(slot) = slots.iter().find(|slot| slot.config.name == *host) else {
                    return RatingHost::NoClone;
                };
                if !slot.scanned {
                    return RatingHost::Down { host: host.clone() };
                }
                clone_on(&slot).map(|clone| (slot, clone))
            }
            // A new placement: only a ticked machine (D4). The Item's own machine above stays
            // its machine; the dispatch holds a new start there while it is unticked.
            None => slots
                .iter()
                .filter(|slot| slot.ticked())
                .find_map(|slot| Some((slot, clone_on(&slot)?))),
        };
        let Some((slot, clone)) = held else {
            return RatingHost::NoClone;
        };
        let host = slot.config.name.clone();
        let Some(client) = slot.client.clone().filter(|client| !client.is_closed()) else {
            return RatingHost::Down { host };
        };
        let probe = slot.probe.as_ref();
        let claude = probe.and_then(|probe| probe.claude.as_ref());
        let home = probe.and_then(|probe| probe.home.clone());
        match (claude, home) {
            (Some(claude), Some(home)) => RatingHost::Ready {
                tools: Box::new(HostTools {
                    claude: claude.path.clone(),
                    git: probe.and_then(|probe| Some(probe.git.as_ref()?.path.clone())),
                    gh: probe.and_then(|probe| Some(probe.gh.as_ref()?.path.clone())),
                    path: probe.map(|probe| probe.path.clone()).unwrap_or_default(),
                    home,
                }),
                host,
                clone,
                client,
            },
            (None, _) => RatingHost::Unfit {
                reason: format!("{host} has no claude: set its claude path in Settings, Hosts"),
                clone,
                client,
            },
            (Some(_), None) => RatingHost::Unfit {
                reason: format!("{host} reported no home folder"),
                clone,
                client,
            },
        }
    }

    /// Waits for the next change to a host after the last wait returned (at once when one
    /// came since), so a check made before it misses none. `false` once the hosts are gone:
    /// nothing changes any more.
    pub(crate) async fn changed(&mut self) -> bool {
        self.changed.changed().await.is_ok()
    }

    /// The first host in order that is settling on the way to a GitHub token (connecting,
    /// still reading its logins, or logged in and retrying), when no host before it is ready:
    /// the host [`HostTokens::logged_in`] waits for.
    #[must_use]
    pub(crate) fn settling_host(&self) -> Option<HostName> {
        lock(&self.slots)
            .iter()
            .find_map(|slot| match slot.login() {
                Login::Out => None,
                Login::Ready => Some(None),
                Login::Settling => Some(Some(slot.config.name.clone())),
            })?
    }

    /// Asks each connected host whose `gh` is not logged in to read its logins again, so a
    /// `gh auth login` after it connected is seen without a Rescan, and each `unreachable`
    /// host to connect at once rather than after its back-off. [`HostTokens::logged_in`]
    /// waits for those reads, and for a reconnect of a host that was logged in.
    pub fn reread_logins(&self) {
        for slot in lock(&self.slots).iter_mut() {
            // A send fails only when the supervisor ended, which owes no read and retries no
            // more.
            if slot.client.is_some() && !slot.gh_logged_in() {
                if slot.commands.send(Command::Logins(None)).is_ok() {
                    slot.logins_owed = true;
                }
            } else if matches!(slot.state, HostState::Unreachable { .. }) {
                let _ = slot.commands.send(Command::Rescan);
            }
        }
    }

    /// Waits until a host's `gh` is logged in and connected, every host before it in order
    /// having reported (so the token's host is the first logged-in one), and says `true`; or
    /// until every host has reported and none is, and says `false`. A host has reported once
    /// it is down or its owed login read came back; one that was logged in and is retrying
    /// (`unreachable`, not `out of date`) reports once it is back. No limit of its own: a
    /// connecting host is down by its `hello` timeout plus [`SCAN_TIMEOUT`] at the latest, and
    /// a retrying one is waited for until it reconnects, sooner after
    /// [`HostTokens::reread_logins`] asked it to connect at once.
    pub async fn logged_in(&self) -> bool {
        let decided = || {
            let first = lock(&self.slots)
                .iter()
                .map(Slot::login)
                .find(|login| !matches!(login, Login::Out));
            match first {
                Some(Login::Settling) => None,
                first => Some(matches!(first, Some(Login::Ready))),
            }
        };
        // The hosts gone: none is logged in.
        self.wait(decided).await.unwrap_or(false)
    }

    /// Waits, at most `limit`, until every host that is not down (`unreachable` or `out of
    /// date`) has scanned its clones once, so [`HostTokens::clone_of`] does not bind a
    /// repository to a later host before an earlier one has scanned. `false` when the limit
    /// passed first.
    pub async fn scanned(&self, limit: Duration) -> bool {
        self.wait_until(limit, || self.all_scanned()).await
    }

    /// The first host that has yet to answer its first scan, down or not: its clones are
    /// unknown, so a [`RatingHost::NoClone`] does not yet say that no host holds the repository.
    #[must_use]
    pub fn owes_a_scan(&self) -> Option<HostName> {
        lock(&self.slots)
            .iter()
            .find(|slot| !slot.scanned)
            .map(|slot| slot.config.name.clone())
    }

    /// Each connected machine, in order, whose last scan holds a clone of `repo`, with its live
    /// client: where an Item of `repo` may run (P3 Task 7, the dev server's port reads).
    #[must_use]
    pub(crate) fn clients_with(&self, repo: &RepoName) -> Vec<(HostName, HostClient)> {
        lock(&self.slots)
            .iter()
            .filter(|slot| slot.ticked())
            .filter(|slot| slot.clones.iter().any(|clone| clone.repo == *repo))
            .filter_map(|slot| {
                let client = slot.client.clone().filter(|client| !client.is_closed())?;
                Some((slot.config.name.clone(), client))
            })
            .collect()
    }

    /// Whether host `host` answered a scan yet; an unknown host has not.
    #[must_use]
    pub(crate) fn has_scanned(&self, host: &HostName) -> bool {
        lock(&self.slots)
            .iter()
            .any(|slot| slot.config.name == *host && slot.scanned)
    }

    /// How long a Worker's call waits for such a host ([`SCAN_OWED_WAIT`]).
    #[must_use]
    pub(crate) fn scan_owed_wait(&self) -> Duration {
        self.scan_owed_wait
    }

    /// Waits, at most `limit`, until `holds` says so; whether it held in the end.
    async fn wait_until(&self, limit: Duration, holds: impl Fn() -> bool) -> bool {
        let waited = tokio::time::timeout(limit, self.wait(|| holds().then_some(()))).await;
        matches!(waited, Ok(Some(()))) || holds()
    }

    /// Waits until `decided` has an answer, looking again after each change to a slot; `None`
    /// when the hosts are gone first.
    async fn wait<T>(&self, decided: impl Fn() -> Option<T>) -> Option<T> {
        let mut changed = self.changed.clone();
        loop {
            changed.borrow_and_update();
            if let Some(answer) = decided() {
                return Some(answer);
            }
            // A closed channel means the hosts are gone: nothing will change any more.
            changed.changed().await.ok()?;
        }
    }

    fn all_scanned(&self) -> bool {
        lock(&self.slots)
            .iter()
            .all(|slot| slot.scanned || slot.is_down())
    }
}

impl Drop for Hosts {
    /// M3: a helper delete that has not ended when the hosts go (the engine stops) does not run
    /// later: the file stays, and the log says so.
    fn drop(&mut self) {
        for (kind, delete) in &self.deletes {
            if !delete.is_finished() {
                tracing::warn!(
                    ?kind,
                    "the helper's file may stay: the engine stopped before its delete ended"
                );
            }
        }
    }
}

/// What every supervisor shares.
struct Context {
    slots: Slots,
    tx: mpsc::Sender<HostEvent>,
    /// Shared with a running [`Hosts::test`], which holds none of the rest.
    options: Arc<HostsOptions>,
    /// Bumped after every change to a slot ([`HostTokens::scanned`] waits on it).
    changed: watch::Sender<()>,
}

/// One host's connect-and-retry loop.
struct Supervisor {
    config: HostConfig,
    epoch: u64,
    commands: mpsc::UnboundedReceiver<Command>,
    context: Arc<Context>,
    /// The last state sent, so the same state twice is one change.
    last: Option<HostState>,
    /// This build's upload landed on this `ssh` host and did not answer (a `noexec` home, a killed
    /// darwin binary). The retries only look, so the whole build does not go up on each, until a
    /// rescan, new settings or a connect ends it. Memory only: a new engine may be another build.
    upload_held: bool,
    /// The delete of this kind's helper an untick began (M2): it ends before the first look at
    /// the helper, so it never removes the one this host checks or installs.
    delete_first: Option<JoinHandle<()>>,
}

impl Supervisor {
    async fn run(mut self) {
        self.set_state(HostState::Connecting).await;
        if let Some(delete) = self.delete_first.take() {
            let _ = delete.await;
        }
        let mut failures: u32 = 0;
        let mut down_since: Option<Timestamp> = None;
        loop {
            let ended = match self.connect().await {
                Ok(client) => {
                    down_since = None;
                    self.upload_held = false;
                    self.set_client(Some(client.clone()));
                    self.set_state(HostState::Ok).await;
                    let up = Instant::now();
                    let ended = self.serve(&client).await;
                    self.set_client(None);
                    if up.elapsed() >= self.context.options.stable_after {
                        failures = 0;
                    }
                    // No error: the set dropped this host's commands, so it is stopped.
                    let Some(error) = ended else { return };
                    error
                }
                Err(error) => error,
            };
            let state = match ended {
                HostError::OutOfDate { helper } => HostState::OutOfDate { helper },
                error @ HostError::UploadDidNotAnswer => {
                    self.upload_held = true;
                    HostState::OutOfDate {
                        helper: error.to_string(),
                    }
                }
                HostError::Wsl(WslError::Stale { installed }) => HostState::OutOfDate {
                    helper: installed.unwrap_or_else(|| "not installed".to_owned()),
                },
                error => HostState::Unreachable {
                    since: down_since
                        .get_or_insert_with(|| self.context.options.clock.now())
                        .clone(),
                    reason: error.to_string(),
                },
            };
            self.set_state(state).await;
            if !self.back_off((self.context.options.retry)(failures)).await {
                return;
            }
            failures = failures.saturating_add(1);
        }
    }

    /// Launches the helper and reads the tools and the clones; the client is ready for
    /// `exec` once this returns.
    async fn connect(&self) -> Result<HostClient, HostError> {
        let launcher = self.launcher().await?;
        let client = HostClient::connect(&launcher).await?;
        self.refresh(&client).await?;
        Ok(client)
    }

    /// Probes the tools, reads the logins and scans the clones, within the scan timeout: a
    /// helper that does not answer by then counts as unreachable. The logins come before the
    /// scan, so a large home delays no one's view of them. A helper whose probe names a clock
    /// too far off is dropped once they are read, whatever its kind ([`clock_off`]): with its
    /// clones and logins known it is a host that is down, which a rating and a Worker wait for
    /// (spec §4.6), not one that holds no clone.
    async fn refresh(&self, client: &HostClient) -> Result<(), HostError> {
        let limit = self.context.options.scan_timeout;
        let settings = &self.config.settings;
        let read = async {
            if let Some(os) = client.os() {
                self.send(HostEvent::Greeted(self.name(), os.to_owned()))
                    .await;
            }
            let probe = client.probe(&overrides_of(settings)).await?;
            // Read as the reply lands, before the send can wait on the actor.
            let off = off_by(&probe, &*self.context.options.clock);
            self.update_slot(|slot| slot.probe = Some(probe.clone()));
            self.send(HostEvent::Probed(self.name(), Box::new(probe)))
                .await;
            self.read_logins(client).await;
            let scan = client.clones(&settings.clone_roots).await?;
            self.update_slot(|slot| {
                slot.clones.clone_from(&scan.clones);
                slot.roots = scan
                    .roots
                    .iter()
                    .filter(|root| root.found)
                    .map(|root| root.path.clone())
                    .collect();
                slot.scanned = true;
            });
            self.send(HostEvent::Scanned(self.name(), scan)).await;
            off.map_or(Ok(()), |seconds| Err(HostError::ClockOff { seconds }))
        };
        tokio::time::timeout(limit, read)
            .await
            .unwrap_or(Err(HostError::Unanswered(limit)))
    }

    /// Takes commands until the helper is gone (its error) or the set stopped this host
    /// (`None`).
    async fn serve(&mut self, client: &HostClient) -> Option<HostError> {
        loop {
            tokio::select! {
                () = client.closed() => return Some(client.why_gone()),
                command = self.commands.recv() => {
                    let command = command?;
                    if let Command::Logins(tag) = command {
                        let read = self.read_logins(client).await;
                        if let Some(tag) = tag {
                            self.update_slot(|slot| slot.login_answers.push((tag, read)));
                        }
                        continue;
                    }
                    self.take(command);
                    if let Err(error) = self.refresh(client).await {
                        // A helper that stopped answering is dropped like one that exited.
                        return Some(error);
                    }
                }
            }
        }
    }

    /// Waits `delay` before the next connect; a command cuts the wait short (a login read's
    /// too, which the connect does). `false` when the set stopped this host.
    async fn back_off(&mut self, delay: Duration) -> bool {
        tokio::select! {
            () = tokio::time::sleep(delay) => true,
            command = self.commands.recv() => command.map(|command| self.take(command)).is_some(),
        }
    }

    fn take(&mut self, command: Command) {
        tracing::debug!(host = %self.config.name, ?command, "host command");
        match command {
            Command::Rescan => self.upload_held = false,
            Command::Settings(settings) => {
                self.upload_held = false;
                self.config.settings = settings;
            }
            // A tagged read the host could not run: its waiter sees the host down.
            Command::Logins(_) => {}
        }
    }

    /// Reads the logins, within the auth timeout. The read is no longer owed either way: a
    /// failed or unanswered one keeps the last logins, so a start waits on it no more.
    async fn read_logins(&self, client: &HostClient) -> bool {
        match logins_within(client, self.context.options.auth_timeout).await {
            Ok(auth) => {
                self.update_slot(|slot| {
                    slot.auth = Some(auth.clone());
                    slot.logins_owed = false;
                });
                self.send(HostEvent::Authed(self.name(), auth)).await;
                true
            }
            Err(error) => {
                tracing::debug!(host = %self.config.name, %error, "logins not read");
                self.update_slot(|slot| slot.logins_owed = false);
                false
            }
        }
    }

    /// The host's launcher, past its upload hold.
    async fn launcher(&self) -> Result<Launcher, HostError> {
        let (launcher, _) = launcher_of(
            &self.config.kind,
            &self.context.options,
            self.upload_held,
            &mut |_| {},
        )
        .await?;
        Ok(launcher)
    }

    fn name(&self) -> HostName {
        self.config.name.clone()
    }

    /// Changes this supervisor's slot, while it is the current one, and says so to anyone
    /// waiting on the slots.
    fn update_slot(&self, change: impl FnOnce(&mut Slot)) {
        if let Some(slot) = lock(&self.context.slots)
            .iter_mut()
            .find(|slot| slot.epoch == self.epoch)
        {
            change(slot);
        }
        self.context.changed.send_replace(());
    }

    fn is_current(&self) -> bool {
        lock(&self.context.slots)
            .iter()
            .any(|slot| slot.epoch == self.epoch)
    }

    fn set_client(&self, client: Option<HostClient>) {
        self.update_slot(|slot| slot.client = client);
    }

    async fn set_state(&mut self, state: HostState) {
        if self.last.as_ref() == Some(&state) {
            return;
        }
        tracing::info!(host = %self.config.name, ?state, "host state");
        self.last = Some(state.clone());
        self.update_slot(|slot| slot.state = state.clone());
        self.send(HostEvent::StateChanged(self.name(), state)).await;
    }

    /// Sends `event`, unless the set has stopped this supervisor: a host that was removed,
    /// or replaced by one of another kind, says nothing more.
    async fn send(&self, event: HostEvent) {
        if !self.is_current() {
            return;
        }
        // An error means the actor is gone, and the engine with it.
        let _ = self.context.tx.send(event).await;
    }
}

/// The launcher of a host of `kind`, with what it did to the helper there: a `wsl` or `ssh` host's
/// needs a helper of this build there, installed from the helper builds when it has one, or under
/// `upload_held` only looked for, and a `wsl` host's the distro's home too. It tells `passed` each
/// step before the helper's as that step passes, the one thing only a test connection reads.
async fn launcher_of(
    kind: &HostKind,
    options: &HostsOptions,
    upload_held: bool,
    passed: &mut (impl FnMut(TestStep) + Send),
) -> Result<(Launcher, Installed), HostError> {
    match kind {
        HostKind::Local => {
            passed(TestStep::passed(TestStepName::Reach, "this machine"));
            passed(TestStep::passed(
                TestStepName::Platform,
                format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            ));
            let launcher = match &options.local_helper {
                Some(helper) => Launcher::local_at(helper),
                None => Launcher::local().map_err(HostError::Launch)?,
            };
            Ok((launcher.owned_by(options.owner.as_deref()), Installed::Kept))
        }
        HostKind::Wsl { distro } => {
            let home = wsl::home(&options.wsl_program, distro).await?;
            passed(TestStep::passed(
                TestStepName::Reach,
                format!("the WSL distro {distro}"),
            ));
            // The one build a `wsl` host takes.
            passed(TestStep::passed(TestStepName::Platform, "Linux x86_64"));
            let installed =
                wsl::ensure_helper(&options.wsl_program, distro, &home, &options.helpers_dir)
                    .await?;
            Ok((
                Launcher::wsl(&options.wsl_program, distro, &home)
                    .owned_by(options.owner.as_deref()),
                installed,
            ))
        }
        HostKind::Ssh { alias } => {
            let helpers = (!upload_held).then_some(&options.helpers_dir);
            let installed = ssh::ready_helper(&options.ssh_program, alias, helpers, passed).await?;
            Ok((
                Launcher::ssh(&options.ssh_program, alias).owned_by(options.owner.as_deref()),
                installed,
            ))
        }
    }
}

/// The tool paths a probe of a host with `settings` takes.
fn overrides_of(settings: &HostSettings) -> ToolOverrides {
    ToolOverrides {
        claude: settings.claude_path.clone(),
        gh: settings.gh_path.clone(),
    }
}

/// How far the clock `probe` names is from `clock`, when too far ([`clock_off`]).
fn off_by(probe: &Probe, clock: &dyn Clock) -> Option<i64> {
    probe
        .now
        .as_ref()
        .and_then(|helper| clock_off(&clock.now(), helper))
}

/// Reads the logins, within `limit`.
async fn logins_within(client: &HostClient, limit: Duration) -> Result<Auth, HostError> {
    tokio::time::timeout(limit, client.auth())
        .await
        .unwrap_or(Err(HostError::Unanswered(limit)))
}

#[cfg(test)]
mod tests {
    use super::{HostEvent, HostFacts};
    use crate::domain::{HostName, HostState, Timestamp};
    use crate::helper::clones::{CloneRoot, CloneScan};
    use crate::host::protocol::{Auth, Probe};

    /// `posix` as the local machine's own path: the same text off Windows; on Windows, the
    /// same folders on drive `C:` (an absolute path there has a drive). The local machine's
    /// paths are always the controller's own (`clone_root`), so a Local case reads them so.
    fn native(posix: &str) -> std::path::PathBuf {
        if cfg!(windows) && posix.starts_with('/') {
            std::path::PathBuf::from(format!("C:{}", posix.replace('/', "\\")))
        } else {
            std::path::PathBuf::from(posix)
        }
    }

    /// Review I3: under an `Order` the clone a repository's trust and Setup are read on is
    /// the Tie's first ticked machine that holds one, never the first in host order; `All`
    /// keeps host order.
    #[test]
    fn the_tied_clone_is_the_ties_not_the_first_in_host_order() {
        use crate::domain::repo_setup::MachineTie;
        use std::path::PathBuf;
        let name = |text: &str| HostName::new(text).unwrap();
        let held = [
            (name("Desktop"), true, Some(PathBuf::from("/d/demo"))),
            (name("Laptop"), true, Some(PathBuf::from("/l/demo"))),
            (name("Ubuntu"), false, Some(PathBuf::from("/u/demo"))),
        ];
        let order = |names: &[&str]| MachineTie::Order(names.iter().map(|n| name(n)).collect());
        assert_eq!(
            super::tied_pick(&order(&["Laptop"]), &held),
            Some((name("Laptop"), PathBuf::from("/l/demo")))
        );
        assert_eq!(
            super::tied_pick(&order(&["Ubuntu"]), &held),
            None,
            "unticked"
        );
        assert_eq!(
            super::tied_pick(&MachineTie::All, &held),
            Some((name("Desktop"), PathBuf::from("/d/demo")))
        );
    }

    /// Issue #24: a board read with no logged-in `gh` names the real cause when no ticked
    /// machine's probe found `gh`: this machine's `PATH` for the local one alone, else the
    /// machines by name; a machine whose `gh` was found, or no probe yet, is no such cause.
    #[test]
    fn no_gh_on_any_ticked_machine_names_the_path() {
        let name = |text: &str| HostName::new(text).unwrap();
        let local = |found: Option<bool>| super::GhSeen {
            name: name("This Mac"),
            local: true,
            found,
        };
        let remote = |text: &str, found: Option<bool>| super::GhSeen {
            name: name(text),
            local: false,
            found,
        };
        assert_eq!(
            super::gh_missing_line(&[local(Some(false))]).as_deref(),
            Some(
                "gh was not found on this machine's PATH: install it in Settings, Machines, \
                 or set its gh path there, then Rescan"
            )
        );
        assert_eq!(
            super::gh_missing_line(&[local(Some(false)), remote("build-box", Some(false))])
                .as_deref(),
            Some(
                "gh was not found on the PATH of This Mac, build-box: install it in Settings, \
                 Machines, or set its gh path there, then Rescan"
            )
        );
        assert_eq!(
            super::gh_missing_line(&[local(Some(false)), remote("build-box", None)]).as_deref(),
            Some(
                "gh was not found on this machine's PATH: install it in Settings, Machines, \
                 or set its gh path there, then Rescan"
            ),
            "a machine not probed yet says nothing"
        );
        assert_eq!(
            super::gh_missing_line(&[local(Some(false)), remote("build-box", Some(true))]),
            None,
            "a found gh that is not logged in is the login's cause"
        );
        assert_eq!(super::gh_missing_line(&[local(None)]), None);
        assert_eq!(super::gh_missing_line(&[]), None);
    }

    /// D11: a clone goes into the machine's first clone folder, else `~/Repositories`.
    #[test]
    fn a_clone_with_no_clone_folder_goes_to_home_repositories() {
        let home = native("/home/dev");
        let local = crate::domain::HostKind::Local;
        assert_eq!(
            super::clone_root(&local, &[], Some(&home)),
            Some(native("/home/dev/Repositories"))
        );
        assert_eq!(
            super::clone_root(
                &local,
                &[native("/home/dev/code"), native("/home/dev/x")],
                Some(&home)
            ),
            Some(native("/home/dev/code")),
            "its first clone folder"
        );
        assert_eq!(super::clone_root(&local, &[], None), None);
    }

    /// P5-R23: a clone folder that is the home folder itself (a fresh machine's only scan root)
    /// is skipped: the clone goes to the next clone folder, else `~/Repositories`, never loose in
    /// the home folder. The home folder stays a scan root, so a clone there is still found.
    #[test]
    fn a_clone_never_goes_loose_into_the_home_folder() {
        let home = native("/home/dev");
        let local = crate::domain::HostKind::Local;
        assert_eq!(
            super::clone_root(&local, &[native("/home/dev")], Some(&home)),
            Some(native("/home/dev/Repositories"))
        );
        assert_eq!(
            super::clone_root(
                &local,
                &[native("/home/dev"), native("/home/dev/code")],
                Some(&home)
            ),
            Some(native("/home/dev/code"))
        );
    }

    /// Final review Minor 3: the clone folder is one the helper accepts, as the shared golden
    /// cases say (`fixtures/clone-folder-cases.json`, read by the fake transport's test too).
    #[test]
    fn the_clone_folder_is_the_first_one_the_helper_accepts() {
        use std::path::PathBuf;
        let cases: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/clone-folder-cases.json"))
                .unwrap();
        for case in cases["cases"].as_array().unwrap() {
            // P5-R38: both rules, the local machine's native one (on its own paths) and a
            // remote machine's POSIX one (on the POSIX strings, whatever the controller's
            // system), give each case's folder: they cannot drift apart.
            let ssh = crate::domain::HostKind::Ssh {
                alias: "box".to_owned(),
            };
            let posix: fn(&str) -> PathBuf = |text| PathBuf::from(text);
            let local: fn(&str) -> PathBuf = native;
            for (kind, path) in [(crate::domain::HostKind::Local, local), (ssh, posix)] {
                let roots: Vec<PathBuf> = case["roots"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|root| path(root.as_str().unwrap()))
                    .collect();
                let home = case["home"].as_str().map(path);
                assert_eq!(
                    super::clone_root(&kind, &roots, home.as_deref()),
                    case["folder"].as_str().map(path),
                    "{} on {kind:?}",
                    case["name"]
                );
            }
        }
    }

    /// P5-R38: a remote machine's paths never meet the controller's path rules: the module that
    /// reads them holds no native path type, no `.join(` and no separator constant (a Windows
    /// controller would join `/home/dev` and `Repositories` with `\`).
    #[test]
    fn a_remote_machines_paths_are_posix_strings_only() {
        use std::path::Path;
        let source = include_str!("../domain/remote_path.rs");
        let shipped = source.split("#[cfg(test)]").next().unwrap();
        for banned in ["Path", ".join(", "MAIN_SEPARATOR", "std::path"] {
            assert!(!shipped.contains(banned), "remote_path.rs uses {banned:?}");
        }
        let ssh = crate::domain::HostKind::Ssh {
            alias: "box".to_owned(),
        };
        let fallback = super::clone_root(&ssh, &[], Some(Path::new("/home/dev"))).unwrap();
        assert_eq!(fallback.to_str(), Some("/home/dev/Repositories"));
        assert!(!fallback.to_str().unwrap().contains('\\'));
    }

    /// The lines of `source` outside its test modules: each `#[cfg(test)]` module (its attributes,
    /// then `mod`) is skipped up to its closing `}` at column 0 (or its `;`), and the shipped code
    /// between and after the modules is kept.
    fn shipped_lines(source: &str) -> Vec<&str> {
        let lines: Vec<&str> = source.lines().collect();
        let mut kept = Vec::new();
        let mut at = 0;
        while at < lines.len() {
            let mut module = at + 1;
            while lines.get(module).is_some_and(|line| line.starts_with("#[")) {
                module += 1;
            }
            if lines[at] == "#[cfg(test)]"
                && lines
                    .get(module)
                    .is_some_and(|line| line.starts_with("mod "))
            {
                at = if lines[module].ends_with(';') {
                    module + 1
                } else {
                    lines[module..]
                        .iter()
                        .position(|line| *line == "}")
                        .map_or(lines.len(), |end| module + end + 1)
                };
            } else {
                kept.push(lines[at]);
                at += 1;
            }
        }
        kept
    }

    /// The lines of a shipped source that may join or push a path: every `.join(` whose argument is
    /// not a separator literal (`", "`, `"\n"`, `" "`, `""`), and every `.push(` on a receiver
    /// that is named like a path, or with a path-shaped literal. No file has an allowed exception
    /// today: a new one is named here, with its reason. Two limits are accepted: a name that fits a
    /// byte buffer too (`buf`, `file`, `base`) would be a false refusal, and a comment line that
    /// shows a join is read as code and refused.
    fn path_joins(source: &str) -> Vec<String> {
        const SEPARATORS: [&str; 4] = ["\", \"", "\"\\n\"", "\" \"", "\"\""];
        const PATH_NAMES: [&str; 11] = [
            "path", "root", "dir", "home", "clone", "worktree", "config", "folder", "base", "file",
            "buf",
        ];
        let mut found = Vec::new();
        for line in shipped_lines(source) {
            for (at, _) in line.match_indices(".join(") {
                let argument = &line[at + ".join(".len()..];
                if !SEPARATORS
                    .iter()
                    .any(|literal| argument.starts_with(&format!("{literal})")))
                {
                    found.push(line.trim().to_owned());
                }
            }
            if line.contains("PathBuf::push(") {
                found.push(line.trim().to_owned());
            }
            for (at, _) in line.match_indices(".push(") {
                let receiver: String = line[..at]
                    .chars()
                    .rev()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let argument = &line[at + ".push(".len()..];
                let named_like_a_path = PATH_NAMES.contains(&receiver.as_str());
                let literal_path = argument.starts_with('"')
                    && argument[1..]
                        .split('"')
                        .next()
                        .is_some_and(|text| text.contains(['/', '\\']));
                if named_like_a_path || literal_path {
                    found.push(line.trim().to_owned());
                }
            }
        }
        found
    }

    /// The files a source mounts as a test module of their own: each `mod <name>;` after
    /// `#[cfg(test)]` and its other attributes, the file its `#[path = "…"]` names, else
    /// `<name>.rs`.
    fn test_module_files(source: &str) -> Vec<String> {
        let lines: Vec<&str> = source.lines().map(str::trim).collect();
        let mut files = Vec::new();
        for (at, line) in lines.iter().enumerate() {
            if *line != "#[cfg(test)]" {
                continue;
            }
            let mut named = None;
            for next in &lines[at + 1..] {
                if !next.starts_with("#[") {
                    if let Some(module) = next
                        .strip_prefix("mod ")
                        .and_then(|rest| rest.strip_suffix(';'))
                    {
                        files.push(named.unwrap_or_else(|| format!("{module}.rs")));
                    }
                    break;
                }
                if let Some(path) = next
                    .strip_prefix("#[path = \"")
                    .and_then(|rest| rest.strip_suffix("\"]"))
                {
                    named = Some(path.to_owned());
                }
            }
        }
        files
    }

    /// A file mounted as a test module is found, through its `#[path]` or by its name.
    #[test]
    fn a_test_module_of_its_own_file_is_found() {
        let source = "mod shipped;\n#[cfg(test)]\n#[path = \"cost.rs\"]\nmod cost;\n\n#[cfg(test)]\nmod more;\n#[cfg(test)]\nmod tests {\n}\n";
        assert_eq!(test_module_files(source), ["cost.rs", "more.rs"]);
    }

    /// The check refuses a path join or push, and lets a separator join and a list push through.
    #[test]
    fn the_path_join_check_refuses_a_path_join_and_a_path_push() {
        for planted in [
            "let log = root.join(\"x\");",
            "let log = dir.join(name);",
            "let log = Path::new(\"/a\").join(\"b\");",
            "path.push(\"b\");",
            "folder.push(name);",
            "clone.push(\"sub/dir\");",
            "PathBuf::push(&mut at, name);",
        ] {
            assert_eq!(path_joins(planted), [planted], "{planted}");
        }
        for allowed in [
            "words.join(\", \")",
            "lines.join(\"\\n\")",
            "words.join(\" \")",
            "words.join(\"\")",
            "paths.push(path.to_owned());",
            "prompt.push('\\n');",
        ] {
            assert_eq!(path_joins(allowed), Vec::<String>::new(), "{allowed}");
        }
        // A test module is not shipped code, and the code after it is.
        let source = "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn b() { root.join(\"x\"); }\n}\n";
        assert_eq!(path_joins(source), Vec::<String>::new());
        let after = "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn b() {}\n}\nfn c() { root.join(\"x\"); }\n#[cfg(test)]\nmod more;\n";
        assert_eq!(path_joins(after), ["fn c() { root.join(\"x\"); }"]);
    }

    /// P5-R39 (re-review 2, outside scope): the controller's work on a machine joins no path of
    /// that machine with the controller's own rules: each goes through `domain::host::path_on`.
    /// A Windows controller would read `/home/dev\.local/...`. Every shipped line of `work/` and
    /// `stdio/` is read, so a new file or a new variable name is caught.
    #[test]
    fn the_work_on_a_machine_joins_its_paths_by_their_own_rule() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut joins = Vec::new();
        let mut read = 0;
        for folder in ["work", "stdio"] {
            let files: Vec<_> = std::fs::read_dir(src.join(folder))
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
                .collect();
            let tests: Vec<String> = files
                .iter()
                .flat_map(|path| test_module_files(&std::fs::read_to_string(path).unwrap()))
                .collect();
            for path in files {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                if tests.contains(&name) {
                    // A test module in a file of its own, such as `writer.rs`'s
                    // `#[cfg(test)] #[path = "snapshot_cost.rs"] mod snapshot_cost;`.
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                read += 1;
                joins.extend(
                    path_joins(&text)
                        .into_iter()
                        .map(|line| format!("{folder}/{name}: {line}")),
                );
            }
        }
        assert!(read > 20, "the walk found only {read} files");
        assert_eq!(
            joins,
            Vec::<String>::new(),
            "a path joined or pushed by the controller's rules"
        );
    }

    /// [`super::spawn`] is the one place the controller starts a process: a start on the
    /// runtime's thread would hold the stdio frames for as long as Windows takes to start it.
    /// The helper (`helper/`) is a process of its own and is left out, and so are tests.
    #[test]
    fn every_process_the_controller_starts_starts_through_spawn() {
        fn sources(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                if path.is_dir() {
                    if name != "helper" && name != "tests" {
                        sources(&path, found);
                    }
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    found.push(path);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        sources(&root, &mut files);
        let mut starts = Vec::new();
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let lines: Vec<&str> = text.lines().collect();
            // Up to the file's test module: `#[cfg(test)]`, other attributes, then `mod`.
            let shipped = (0..lines.len())
                .find(|&at| {
                    lines[at] == "#[cfg(test)]"
                        && lines[at + 1..]
                            .iter()
                            .find(|line| !line.starts_with("#["))
                            .is_some_and(|line| line.starts_with("mod "))
                })
                .unwrap_or(lines.len());
            for (index, line) in lines[..shipped].iter().enumerate() {
                let starts_one = line.contains(".spawn()") || line.contains(".output()");
                if starts_one && !line.contains("spawn_blocking") {
                    starts.push(format!("{}:{}", file.display(), index + 1));
                }
            }
        }
        assert_eq!(
            starts,
            Vec::<String>::new(),
            "a process started outside host::spawn"
        );
    }

    /// Spec §4.6: Items stay queued while a host is down. A refusal before the scan would leave no
    /// clones and no login, so a rating would fail "no host holds a clone" and a sole host read as
    /// no login, neither naming the clock.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_host_off_on_its_first_connect_has_its_clones_and_logins_read_and_is_down() {
        use std::sync::Arc;
        use std::time::Duration;

        use tokio::sync::mpsc;

        use super::{Hosts, HostsOptions, RatingHost};
        use crate::domain::{HostConfig, HostKind, HostSettings, RepoName};
        use crate::host::protocol::HELPER_PROTOCOL;
        use crate::store::FixedClock;

        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("helper");
        testkit::proc::script(
            &fake,
            &format!(
                r#"#!/bin/sh
while read -r line; do
  id=$(printf '%s' "$line" | sed 's/.*"id":"\([^"]*\)".*/\1/')
  case "$line" in
    *'"type":"hello"'*) printf '{{"type":"hello","id":"%s","protocol":{HELPER_PROTOCOL},"version":"{version}","os":"linux","arch":"x86_64"}}\n' "$id" ;;
    *'"type":"probe"'*) printf '{{"type":"probe","id":"%s","claude":null,"gh":null,"git":null,"home":null,"now":"2026-11-09T12:00:00.000Z"}}\n' "$id" ;;
    *'"type":"auth"'*) printf '{{"type":"auth","id":"%s","claude":{{"loggedIn":false}},"gh":{{"loggedIn":true,"login":"reviewer-a"}}}}\n' "$id" ;;
    *) printf '{{"type":"clones","id":"%s","clones":[{{"repo":"acme/demo","path":"/srv/demo"}}],"roots":[]}}\n' "$id" ;;
  esac
done
"#,
                version = env!("CARGO_PKG_VERSION"),
            ),
        );
        let name = HostName::new("acme-build").unwrap();
        let (tx, mut events) = mpsc::channel(64);
        let hosts = Hosts::with_options(
            vec![HostConfig {
                name: name.clone(),
                kind: HostKind::Local,
                settings: HostSettings::default(),
            }],
            tx,
            HostsOptions {
                local_helper: Some(fake),
                clock: Arc::new(FixedClock(
                    Timestamp::new("2026-11-09T12:02:00.000Z").unwrap(),
                )),
                retry: |_| Duration::from_secs(60),
                ..HostsOptions::default()
            },
        );
        let tokens = hosts.tokens();
        let (mut authed, mut scanned) = (false, false);
        let reason = loop {
            let event = tokio::time::timeout(Duration::from_secs(10), events.recv())
                .await
                .unwrap()
                .unwrap();
            match event {
                HostEvent::Authed(..) => authed = true,
                HostEvent::Scanned(..) => scanned = true,
                HostEvent::StateChanged(_, HostState::Unreachable { reason, .. }) => break reason,
                _ => {}
            }
        };
        assert_eq!(
            reason,
            "this machine's clock and the host's differ by 120 s; fix the one that is wrong"
        );
        assert!(authed, "its logins were read");
        assert!(scanned, "its clones were scanned");
        let repo = RepoName::new("acme/demo").unwrap();
        assert!(
            matches!(tokens.rating_host(&repo), RatingHost::Down { host } if host == name),
            "a rating waits for it"
        );
        assert_eq!(tokens.owes_a_scan(), None);
        assert_eq!(tokens.settling_host(), Some(name), "not read as no login");
    }

    /// The actor publishes a snapshot only when the facts changed, and the HUD never sees the
    /// helper's clock: a rescan that found the same tools raises no `rev`.
    #[test]
    fn a_probe_that_differs_by_its_clock_alone_changes_no_fact() {
        let name = HostName::new("acme-build").unwrap();
        let at = |text: &str| Probe {
            now: Some(Timestamp::new(text).unwrap()),
            ..Probe::default()
        };
        let mut facts = HostFacts::default();
        facts.apply(HostEvent::Probed(
            name.clone(),
            Box::new(at("2026-11-09T12:00:00.000Z")),
        ));
        let before = facts.clone();
        facts.apply(HostEvent::Probed(
            name,
            Box::new(at("2026-11-09T12:05:00.000Z")),
        ));
        assert_eq!(facts, before);
    }

    #[test]
    fn host_facts_start_connecting_and_fold_each_event() {
        let name = HostName::new("acme-build").unwrap();
        let mut facts = HostFacts::default();
        assert_eq!(facts.state, HostState::Connecting);
        let probe = Probe {
            home: Some("/home/acme".into()),
            ..Probe::default()
        };
        let scan = CloneScan {
            clones: Vec::new(),
            roots: vec![CloneRoot {
                path: "/home/acme/code".into(),
                found: false,
            }],
        };
        facts.apply(HostEvent::Probed(name.clone(), Box::new(probe.clone())));
        facts.apply(HostEvent::Scanned(name.clone(), scan.clone()));
        facts.apply(HostEvent::StateChanged(name.clone(), HostState::Ok));
        facts.apply(HostEvent::Authed(name.clone(), Auth::default()));
        assert_eq!(
            facts,
            HostFacts {
                state: HostState::Ok,
                probe: Some(probe.clone()),
                auth: Some(Auth::default()),
                scan: scan.clone(),
                os: None,
                room: None,
            }
        );
        let down = HostState::OutOfDate {
            helper: "0.0.1".to_owned(),
        };
        facts.apply(HostEvent::StateChanged(name, down.clone()));
        assert_eq!(facts.state, down);
        assert_eq!(facts.probe, Some(probe), "a host down keeps what it knew");
        assert_eq!(facts.scan, scan);
    }
}
