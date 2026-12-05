//! Hosts: the named places where clones live and where `claude`, `gh` and `git` run.
//!
//! The controller keeps an ordered list of hosts. Each has a kind (how its helper is
//! launched), settings (path overrides and clone folders) and, while the engine runs, a state.
//! When two hosts hold a clone of the same repository, the first host in the list wins.
//! [`HostList`] owns the list's rules: exactly one `local` host, unique names, kinds whose
//! names can go on a command line, and "agents may run here" off only on the `local` host.
//!
//! User-flow P5 calls a host a **Machine** in the HUD and in new modules (D14, P5-R6): the two
//! words are one thing. A machine's tick, "agents may run here", is [`HostSettings::agents`]
//! (D4, P5-R3); an untick of a WSL or SSH machine removes it from the list, so only the local
//! machine, where Jarvis runs, is listed with it off. [`AccountFit`] says whether a machine's
//! GitHub sign-in is the workspace's one account (D5): [`workspace_account`] is the first ticked
//! machine's login, [`account_refusal`] and [`tick_refusals`] refuse a tick of a machine signed
//! in as another, and the dispatch holds the starts of one whose login changed after its tick.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use ts_rs::TS;

use super::agents::CLOCK_SKEW;
use super::ids::Timestamp;

/// The agents at once a machine may run: the one limit on how many agents run (issue #35: a
/// batch has none of its own).
pub(crate) const AGENTS_AT_ONCE: std::ops::RangeInclusive<u8> = 1..=4;

/// The agents at once a machine runs when nothing says.
pub(crate) const DEFAULT_AGENTS_AT_ONCE: u8 = 2;

/// The builds at once and the model calls at once a machine may run (bounded resources): each
/// 1 to 8.
pub(crate) const PLACES_AT_ONCE: std::ops::RangeInclusive<u8> = 1..=8;

/// The model calls at once a machine runs when nothing says (bounded resources).
pub(crate) const DEFAULT_CALLS_AT_ONCE: u8 = 4;

/// The builds at once of Auto before the machine's memory was read (bounded resources).
pub(crate) const AUTO_BUILDS_UNREAD: u8 = 2;

/// The memory one build place of Auto stands for (bounded resources): 4 GiB.
const MEMORY_PER_BUILD: u64 = 4 << 30;

/// How far a host's clock may be from the controller's, in seconds, before the host counts as
/// down: inside the [`CLOCK_SKEW`] the adoption rule allows a host's `startedAt`.
pub const MAX_CLOCK_OFF: i64 = 45;

const _: () = assert!(
    MAX_CLOCK_OFF.unsigned_abs() * 1_000 < CLOCK_SKEW,
    "a host that passes the clock check must never have its new rows filtered"
);

/// The whole seconds between the two clocks, either way, when over [`MAX_CLOCK_OFF`] (spec §4.6).
#[must_use]
pub fn clock_off(controller: &Timestamp, helper: &Timestamp) -> Option<i64> {
    let seconds = (controller.epoch_millis() - helper.epoch_millis()).abs() / 1_000;
    (seconds > MAX_CLOCK_OFF).then_some(seconds)
}

/// The longest host name, in characters.
pub(crate) const MAX_HOST_NAME: usize = 64;

/// A host's name, as Settings lists it: 1 to 64 characters, not only blanks.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, TS)]
#[ts(export, type = "string")]
pub struct HostName(String);

/// A host name that is empty, blank or longer than [`MAX_HOST_NAME`] characters.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a host name has 1 to {MAX_HOST_NAME} characters, not only blanks: {0:?}")]
pub struct HostNameError(pub String);

impl HostName {
    /// Wraps `text`.
    ///
    /// # Errors
    /// [`HostNameError`] when `text` is blank or longer than [`MAX_HOST_NAME`] characters.
    pub fn new(text: impl Into<String>) -> Result<Self, HostNameError> {
        let text = text.into();
        if text.trim().is_empty() || text.chars().count() > MAX_HOST_NAME {
            return Err(HostNameError(text));
        }
        Ok(Self(text))
    }

    /// The name of the `local` host: the machine's, as its owner calls it.
    #[must_use]
    pub fn this_machine() -> Self {
        let name = if cfg!(target_os = "macos") {
            "This Mac"
        } else if cfg!(windows) {
            "This PC"
        } else {
            "This machine"
        };
        Self(name.to_owned())
    }

    /// The name as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for HostName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for HostName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for HostName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

/// How a host's helper is launched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "lowercase")]
#[ts(export)]
pub enum HostKind {
    /// This machine: the engine binary itself, as `jarvis-engine host`.
    Local,
    /// A WSL distro, through `wsl.exe` (Windows only).
    Wsl {
        /// The distro's name, as `wsl.exe -l -q` lists it.
        distro: String,
    },
    /// A machine over SSH, through the system's `ssh` and the user's own ssh config.
    Ssh {
        /// The `ssh` config alias.
        alias: String,
    },
}

/// A host's settings, which the user edits in Settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct HostSettings {
    /// The `claude` to run, which wins over the one on `PATH`.
    #[ts(type = "string | null")]
    pub claude_path: Option<PathBuf>,
    /// The `gh` to run, which wins over the one on `PATH`.
    #[ts(type = "string | null")]
    pub gh_path: Option<PathBuf>,
    /// The folders whose clones the host's scan finds.
    #[ts(type = "Array<string>")]
    pub clone_roots: Vec<PathBuf>,
    /// The name a QA link reaches this host by, in place of `localhost` (spec §4.8), such as its
    /// Tailscale name: one word of `[A-Za-z0-9.-]`. A store written before it reads none.
    #[serde(default)]
    pub qa_address: Option<String>,
    /// How many agents run on this host at once, 1 to 4 (user-flow P3; was the workspace's
    /// `maxWorkers`). A store written before it reads 2.
    #[serde(default = "default_agents_at_once")]
    pub agents_at_once: u8,
    /// "Agents may run here" (user-flow P5, D4): the machine's tick. Off, no agent, trust write,
    /// clone, install or sign-in goes to it; only the local machine may be listed with it off.
    /// A store written before it reads true.
    #[serde(default = "yes")]
    pub agents: bool,
    /// How many builds run on this host at once (bounded resources): its checks, own commands,
    /// automated QA runs and busy Workers, 1 to 8; none is Auto, the machine's memory over
    /// 4 GiB ([`HostSettings::builds_at_once_with`]). A store written before it reads Auto.
    #[serde(default)]
    pub builds_at_once: Option<u8>,
    /// How many one-shot model calls (`claude -p`: a review, the QA author, the plan reviewer,
    /// the design check, a setup read, an issue draft, an own step's review or fresh agent) run
    /// on this host at once (bounded resources), 1 to 8. A store written before it reads 4.
    #[serde(default = "default_calls_at_once")]
    pub calls_at_once: u8,
}

/// The value of a flag that a store written before it reads as on.
const fn yes() -> bool {
    true
}

/// The agents at once of a host that names none.
fn default_agents_at_once() -> u8 {
    DEFAULT_AGENTS_AT_ONCE
}

/// The model calls at once of a host that names none (bounded resources).
fn default_calls_at_once() -> u8 {
    DEFAULT_CALLS_AT_ONCE
}

/// Builds at once's Auto on a machine whose memory is `memory_total` bytes, as its last room
/// read found it (bounded resources): the memory over 4 GiB, at least 1 and at most 8; 2 while
/// the memory was not read.
#[must_use]
pub(crate) fn builds_auto(memory_total: Option<u64>) -> u8 {
    memory_total.map_or(AUTO_BUILDS_UNREAD, |total| {
        let places = (total / MEMORY_PER_BUILD).clamp(
            u64::from(*PLACES_AT_ONCE.start()),
            u64::from(*PLACES_AT_ONCE.end()),
        );
        u8::try_from(places).unwrap_or(*PLACES_AT_ONCE.end())
    })
}

impl Default for HostSettings {
    fn default() -> Self {
        Self {
            claude_path: None,
            gh_path: None,
            clone_roots: Vec::new(),
            qa_address: None,
            agents_at_once: DEFAULT_AGENTS_AT_ONCE,
            agents: true,
            builds_at_once: None,
            calls_at_once: DEFAULT_CALLS_AT_ONCE,
        }
    }
}

impl HostSettings {
    /// The builds at once this machine runs: the number set, else Auto on a machine whose
    /// memory is `memory_total` bytes ([`builds_auto`]).
    #[must_use]
    pub(crate) fn builds_at_once_with(&self, memory_total: Option<u64>) -> u8 {
        self.builds_at_once
            .unwrap_or_else(|| builds_auto(memory_total))
    }

    /// Why these settings cannot be saved, if they cannot: agents at once is 1 to 4, builds at
    /// once Auto or 1 to 8, model calls at once 1 to 8, and a QA address is a host name, one
    /// word of `[A-Za-z0-9.-]` with a letter or digit (so neither `.` nor `..`), not led by `-`.
    pub(crate) fn refusal(&self) -> Option<String> {
        if !AGENTS_AT_ONCE.contains(&self.agents_at_once) {
            return Some(format!(
                "agents at once must be 1 to 4, not {}",
                self.agents_at_once
            ));
        }
        if let Some(builds) = self.builds_at_once
            && !PLACES_AT_ONCE.contains(&builds)
        {
            return Some(format!(
                "builds at once must be Auto or 1 to 8, not {builds}"
            ));
        }
        if !PLACES_AT_ONCE.contains(&self.calls_at_once) {
            return Some(format!(
                "model calls at once must be 1 to 8, not {}",
                self.calls_at_once
            ));
        }
        let address = self.qa_address.as_deref()?;
        let fits = !address.starts_with('-')
            && address.chars().any(|letter| letter.is_ascii_alphanumeric())
            && address
                .chars()
                .all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '.' | '-'));
        (!fits).then(|| {
            format!("the QA address is not a host name, one word of letters, digits, . and - with a letter or digit, not led by -: {address}")
        })
    }
}

/// One host of the controller's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HostConfig {
    /// Its name, unique in the list.
    pub name: HostName,
    /// How its helper is launched.
    pub kind: HostKind,
    /// Its path overrides and clone folders.
    pub settings: HostSettings,
}

impl HostConfig {
    /// The `local` host of a first start: named after the machine, with `clone_roots` (the
    /// usual clone folders of the home that exist) and no path overrides.
    #[must_use]
    fn first_local(clone_roots: Vec<PathBuf>) -> Self {
        Self {
            name: HostName::this_machine(),
            kind: HostKind::Local,
            settings: HostSettings {
                claude_path: None,
                gh_path: None,
                clone_roots,
                ..HostSettings::default()
            },
        }
    }

    /// Whether `next` can keep this host's helper: the same name and kind. Only the
    /// settings may differ, and a running helper takes those with a new probe and scan.
    #[must_use]
    pub(crate) fn keeps_helper(&self, next: &Self) -> bool {
        self.name == next.name && self.kind == next.kind
    }
}

/// Why a host list is refused: every reason, in list order.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}", .0.join("\n"))]
pub struct HostListRefusal(pub Vec<String>);

/// The controller's hosts, in the user's order: exactly one `local` host, no name twice, no
/// `wsl` distro or `ssh` alias that is empty or starts with `-` (it goes on a command line,
/// where it would read as an option), nor an `ssh` alias that holds whitespace, and no QA
/// address [`HostSettings::refusal`] refuses, and "agents may run here" off only on the `local`
/// host (D4: an untick removes a WSL or SSH machine).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct HostList(Vec<HostConfig>);

impl HostList {
    /// The list `hosts` makes.
    ///
    /// # Errors
    /// [`HostListRefusal`] with every rule `hosts` breaks.
    pub fn new(hosts: Vec<HostConfig>) -> Result<Self, HostListRefusal> {
        let mut reasons = Vec::new();
        match hosts
            .iter()
            .filter(|host| host.kind == HostKind::Local)
            .count()
        {
            1 => {}
            0 => reasons.push("the list has no local host".to_owned()),
            n => reasons.push(format!("the list has {n} local hosts; it takes one")),
        }
        for (index, host) in hosts.iter().enumerate() {
            let first = hosts.iter().position(|other| other.name == host.name);
            if first == Some(index)
                && hosts[index + 1..]
                    .iter()
                    .any(|other| other.name == host.name)
            {
                reasons.push(format!("two hosts are named {}", host.name));
            }
            if let Some(reason) = host.kind.refusal() {
                reasons.push(format!("{}: {reason}", host.name));
            }
            if let Some(reason) = host.settings.refusal() {
                reasons.push(format!("{}: {reason}", host.name));
            }
            if !host.settings.agents && host.kind != HostKind::Local {
                reasons.push(format!("untick removes {}", host.name));
            }
        }
        if reasons.is_empty() {
            Ok(Self(hosts))
        } else {
            Err(HostListRefusal(reasons))
        }
    }

    /// The list of a first start: [`HostConfig::first_local`] alone.
    #[must_use]
    pub fn first_start(clone_roots: Vec<PathBuf>) -> Self {
        Self(vec![HostConfig::first_local(clone_roots)])
    }

    /// The hosts, in order.
    #[must_use]
    pub fn as_slice(&self) -> &[HostConfig] {
        &self.0
    }

    /// The host named `name`.
    #[must_use]
    pub(crate) fn get(&self, name: &HostName) -> Option<&HostConfig> {
        self.0.iter().find(|host| host.name == *name)
    }
}

impl<'de> Deserialize<'de> for HostList {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(Vec::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

impl HostKind {
    /// Why this kind's distro or alias cannot go on a command line, if it cannot.
    pub(crate) fn refusal(&self) -> Option<String> {
        let (what, name) = match self {
            Self::Local => return None,
            Self::Wsl { distro } => ("WSL distro", distro),
            Self::Ssh { alias } => ("SSH alias", alias),
        };
        if name.trim().is_empty() {
            Some(format!("the {what} is empty"))
        } else if name.starts_with('-') {
            Some(format!("the {what} starts with -: {name}"))
        } else if matches!(self, Self::Ssh { .. }) && name.contains(char::is_whitespace) {
            Some(format!("the {what} holds whitespace: {name}"))
        } else {
            None
        }
    }
}

/// Where a host's connection is. A live fact: never stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "kebab-case")]
#[ts(export)]
pub enum HostState {
    /// Its helper is being started for the first time.
    Connecting,
    /// Its helper answered `hello` with this build's protocol and version, and its tools and
    /// clones are known.
    Ok,
    /// Its helper exited or never answered; the controller retries on [`next_retry`]'s
    /// schedule, and a Run's calls to it wait.
    Unreachable {
        /// When it went down; a failed retry keeps it.
        since: Timestamp,
        /// Why, for the Hosts section.
        reason: String,
    },
    /// Its helper speaks another protocol or is another build.
    OutOfDate {
        /// The helper's build version (and protocol, when that differs), or why it has none, as the
        /// Hosts section shows it.
        helper: String,
    },
}

/// Whether a machine's GitHub sign-in is the workspace's one account (D5): a live fact of the
/// snapshot's machine row. The workspace's account is the login of the GitHub token's machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum AccountFit {
    /// Signed in as the workspace's account.
    Same,
    /// Signed in as another account: the machine takes no start, and its row is red.
    Other {
        /// The machine's account.
        login: String,
        /// The workspace's account.
        workspace: String,
    },
    /// Not signed in, or no account known yet.
    None,
}

/// One machine's GitHub sign-in, as the one-account rule reads it (D5): built at the boundary
/// from a stored host (its tick) and its live login read, in the user's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubSignIn {
    /// Its name.
    pub name: HostName,
    /// "Agents may run here" ([`HostSettings::agents`]).
    pub ticked: bool,
    /// Its `gh` login, while `gh` is signed in and names one; none before a login read.
    pub login: Option<String>,
}

/// The workspace's GitHub account (D5, F5): the login of the first ticked machine in order that
/// is signed in, the GitHub token's machine. None while no ticked machine is.
#[must_use]
pub fn workspace_account(machines: &[GithubSignIn]) -> Option<&str> {
    machines
        .iter()
        .filter(|machine| machine.ticked)
        .find_map(|machine| machine.login.as_deref())
}

/// Why the workspace has no GitHub account now (P5-C7, §10 rule 4): two ticked machines are
/// signed in as different logins (compared ignoring case). Then every start and every GitHub
/// write waits, and no token is given, until one account is left: the line names each login,
/// in machine order. None while the ticked machines agree.
#[must_use]
pub fn accounts_disagree(machines: &[GithubSignIn]) -> Option<String> {
    let logins: Vec<&str> = machines
        .iter()
        .filter(|machine| machine.ticked)
        .filter_map(|machine| machine.login.as_deref())
        .collect();
    disagree_line(&logins)
}

/// [`accounts_disagree`]'s line of `logins` (the ticked machines' logins in order, the same one
/// more than once allowed): none with one distinct login or none.
#[must_use]
pub(crate) fn disagree_line(logins: &[&str]) -> Option<String> {
    let mut distinct: Vec<&str> = Vec::new();
    for login in logins {
        if !distinct.iter().any(|seen| seen.eq_ignore_ascii_case(login)) {
            distinct.push(login);
        }
    }
    let (last, rest) = distinct.split_last()?;
    if rest.is_empty() {
        return None;
    }
    let rest: Vec<String> = rest.iter().map(|login| format!("@{login}")).collect();
    Some(format!(
        "{ACCOUNTS_DISAGREE}{} and @{last}{SIGN_IN_TO_ONE}",
        rest.join(", ")
    ))
}

/// The lead of [`accounts_disagree`]'s line.
pub(crate) const ACCOUNTS_DISAGREE: &str = "Machines are signed in to GitHub as ";

/// The end of [`accounts_disagree`]'s line.
const SIGN_IN_TO_ONE: &str = ": sign them in to one account";

/// Whether machine `name`'s GitHub sign-in is the workspace's account ([`workspace_account`]):
/// logins compare ignoring case, as GitHub's do; a machine with no login, or none known, is
/// [`AccountFit::None`].
#[must_use]
pub fn account_fit(machines: &[GithubSignIn], name: &HostName) -> AccountFit {
    let login = machines
        .iter()
        .find(|machine| machine.name == *name)
        .and_then(|machine| machine.login.as_deref());
    match (login, workspace_account(machines)) {
        (Some(login), Some(workspace)) if login.eq_ignore_ascii_case(workspace) => AccountFit::Same,
        (Some(login), Some(workspace)) => AccountFit::Other {
            login: login.to_owned(),
            workspace: workspace.to_owned(),
        },
        _ => AccountFit::None,
    }
}

/// Why machine `ticked` may not be ticked (D5): it is signed in to GitHub as another account
/// than the other ticked machines' one ("<machine> is signed in to GitHub as @x; Jarvis uses
/// @y."). Judged against the others, so ticking a machine that comes first in order does not
/// make its account win. None with no login read yet (the hold at its starts covers it later),
/// or with no other ticked machine signed in.
#[must_use]
pub fn account_refusal(machines: &[GithubSignIn], ticked: &HostName) -> Option<String> {
    let login = machines
        .iter()
        .find(|machine| machine.name == *ticked)?
        .login
        .as_deref()?;
    let others: Vec<GithubSignIn> = machines
        .iter()
        .filter(|machine| machine.name != *ticked)
        .cloned()
        .collect();
    let workspace = workspace_account(&others)?;
    (!login.eq_ignore_ascii_case(workspace))
        .then(|| format!("{ticked} is signed in to GitHub as @{login}; Jarvis uses @{workspace}."))
}

/// The account refusals of a new host list (`hosts.set`, D5): [`account_refusal`] for each
/// machine of `machines` (the new list's sign-ins, in its order) that it ticks and `before` (the
/// stored list) did not: one that was ticked before and whose login changed since is held at
/// its starts instead, so a list that only changes another setting still saves.
#[must_use]
pub fn tick_refusals(before: &[HostConfig], machines: &[GithubSignIn]) -> Vec<String> {
    machines
        .iter()
        .filter(|machine| machine.ticked)
        .filter(|machine| {
            !before
                .iter()
                .any(|host| host.name == machine.name && host.settings.agents)
        })
        .filter_map(|machine| account_refusal(machines, &machine.name))
        .collect()
}

impl Machine {
    /// The ticked machines' GitHub logins, in order, as their fits name them: the workspace's
    /// for one that is `same`, its own for one that is `other`.
    fn login(&self) -> Option<&str> {
        match &self.account {
            AccountFit::Other { login, .. } => Some(login),
            AccountFit::Same | AccountFit::None => None,
        }
    }
}

/// [`accounts_disagree`] over the dispatch's machines (P5-C7): their fits say it, as the
/// workspace's account and each `other` login.
#[must_use]
pub(crate) fn machines_disagree(machines: &[Machine]) -> Option<String> {
    let ticked: Vec<&Machine> = machines.iter().filter(|machine| machine.ticked).collect();
    let workspace = ticked.iter().find_map(|machine| match &machine.account {
        AccountFit::Other { workspace, .. } => Some(workspace.as_str()),
        AccountFit::Same | AccountFit::None => None,
    })?;
    let logins: Vec<&str> = std::iter::once(workspace)
        .chain(ticked.iter().filter_map(|machine| machine.login()))
        .collect();
    disagree_line(&logins)
}

/// What the dispatch reads of one machine (user-flow P3 Task 7): its name, how many agents it
/// runs at once ([`HostSettings::agents_at_once`]), whether it takes a start
/// ([`HostState::takes_starts`]), whether agents may run there ([`HostSettings::agents`], D4),
/// whether its GitHub sign-in is the workspace's account ([`account_fit`], D5) and whether its
/// room is under a floor (`room::low`, bounded resources). The
/// boundary builds the list from the stored hosts, in order, and their live facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Machine {
    /// Its name.
    pub name: HostName,
    /// Its agents at once.
    pub agents_at_once: u8,
    /// Whether it takes a start ([`HostState::takes_starts`]).
    pub up: bool,
    /// "Agents may run here": off, it takes no start.
    pub ticked: bool,
    /// Its GitHub account's fit: `other`, it takes no start.
    pub account: AccountFit,
    /// Whether its room is under a floor (bounded resources, `room::low` of its last read):
    /// some, it takes no new start; none while its room is above the floors or not read yet.
    pub low: Option<super::room::Low>,
}

impl HostState {
    /// Whether a start may go to a host in this state (P3 Task 7, the one rule the actor's
    /// machines read): `ok`, or `connecting` (its helper is starting; a start waits for it there,
    /// as it waits for a host's first scan). `unreachable` and `out of date` take none: an out
    /// of date helper runs nothing until it is replaced. The HUD's MACHINE DOWN counts only
    /// `unreachable` (an agent on an out-of-date host may still run, its row unread), so an
    /// out-of-date host holds starts but shows no MACHINE DOWN.
    #[must_use]
    pub fn takes_starts(&self) -> bool {
        matches!(self, Self::Ok | Self::Connecting)
    }
}

/// One step of a host's test connection (`host.test`, spec §4.7), in the order the test runs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum TestStepName {
    /// The host answers at all.
    Reach,
    /// The machine has a helper build, and a shell that answers.
    Platform,
    /// The helper there is this build, installed if need be, and answers.
    Helper,
    /// The host's clock is near this machine's (spec §4.6).
    Clock,
    /// `claude` is there.
    Claude,
    /// `gh` is there.
    Gh,
    /// `claude` and `gh` are logged in.
    Logins,
    /// The clones found.
    Clones,
}

impl TestStepName {
    /// Every step, in the order the test runs them.
    const ALL: [Self; 8] = [
        Self::Reach,
        Self::Platform,
        Self::Helper,
        Self::Clock,
        Self::Claude,
        Self::Gh,
        Self::Logins,
        Self::Clones,
    ];

    /// Whether this step must have passed for the host to be added: it would only ever read as
    /// down. The others may warn, of a missing tool or login or no clones, as the user may fix
    /// those after adding.
    const fn blocks(self) -> bool {
        matches!(
            self,
            Self::Reach | Self::Platform | Self::Helper | Self::Clock
        )
    }

    /// The first step `steps` does not hold: the one a test that stops now stopped at.
    #[must_use]
    pub fn next_after(steps: &[TestStep]) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|name| steps.iter().all(|step| step.step != *name))
    }
}

/// What one step of a host's test connection found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TestStep {
    /// Which step.
    pub step: TestStepName,
    /// It passed.
    pub ok: bool,
    /// It did not pass, and what it found keeps no host out: a tool or login missing, no clones. A
    /// read of them that failed is no warning, and keeps it out.
    pub warn: bool,
    /// What it found, or why it did not pass, for Settings.
    pub detail: String,
}

impl TestStep {
    /// A step that passed.
    #[must_use]
    pub fn passed(step: TestStepName, detail: impl Into<String>) -> Self {
        Self {
            step,
            ok: true,
            warn: false,
            detail: detail.into(),
        }
    }

    /// A step that did not pass and keeps the host out.
    #[must_use]
    pub fn failed(step: TestStepName, detail: impl Into<String>) -> Self {
        Self {
            step,
            ok: false,
            warn: false,
            detail: detail.into(),
        }
    }

    /// A step that did not pass, for the user to fix after adding the host.
    #[must_use]
    pub fn warned(step: TestStepName, detail: impl Into<String>) -> Self {
        Self {
            step,
            ok: false,
            warn: true,
            detail: detail.into(),
        }
    }
}

/// Whether a host's test passed (spec §4.7): each step that [blocks](TestStepName::blocks) is there
/// and ok, so a test that stopped early does not pass, and no other step failed. A warning passes.
#[must_use]
pub fn test_passed(steps: &[TestStep]) -> bool {
    let required = TestStepName::ALL
        .into_iter()
        .filter(|name| name.blocks())
        .all(|name| steps.iter().any(|step| step.step == name && step.ok));
    required && steps.iter().all(|step| step.ok || step.warn)
}

/// How long the controller waits before reconnecting a host after the `attempt`-th failure
/// in a row (0 for the first): 5 s, 15 s, 60 s, then every 5 minutes.
#[must_use]
pub(crate) fn next_retry(attempt: u32) -> Duration {
    Duration::from_secs(match attempt {
        0 => 5,
        1 => 15,
        2 => 60,
        _ => 300,
    })
}

/// `rel` under `base`, a path on a machine (P5-R39): a POSIX path (it starts at `/`: a WSL or
/// ssh machine's, or this machine's off Windows) is joined with `/`
/// ([`super::remote_path::join`]), whatever the controller's system; any other (a Windows
/// path, only ever this machine's on a Windows controller) by the native rule. A `PathBuf` only
/// carries the string to the helper.
#[must_use]
pub(crate) fn path_on(base: &Path, rel: &str) -> PathBuf {
    let text = base.to_string_lossy();
    if text.starts_with('/') {
        PathBuf::from(super::remote_path::join(&text, rel))
    } else {
        base.join(rel)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use std::path::PathBuf;

    use super::{
        AccountFit, GithubSignIn, HostConfig, HostKind, HostList, HostListRefusal, HostName,
        HostSettings, HostState, MAX_HOST_NAME, TestStep, TestStepName, account_fit,
        account_refusal, accounts_disagree, clock_off, next_retry, test_passed, tick_refusals,
        workspace_account,
    };
    use crate::domain::Timestamp;

    /// A test whose every step passed.
    fn all_passed() -> Vec<TestStep> {
        TestStepName::ALL
            .into_iter()
            .map(|name| TestStep::passed(name, "fine"))
            .collect()
    }

    /// `all_passed` with `other` in its place.
    fn all_but(other: &TestStep) -> Vec<TestStep> {
        let mut steps = all_passed();
        for step in &mut steps {
            if step.step == other.step {
                step.clone_from(other);
            }
        }
        steps
    }

    #[test]
    fn a_test_whose_every_step_passed_passes() {
        assert!(test_passed(&all_passed()));
    }

    /// Spec §4.7: the user may fix a login or a tool after adding the host.
    #[test]
    fn a_missing_tool_login_or_clone_warns_and_the_test_still_passes() {
        for name in [
            TestStepName::Claude,
            TestStepName::Gh,
            TestStepName::Logins,
            TestStepName::Clones,
        ] {
            assert!(
                test_passed(&all_but(&TestStep::warned(name, "no"))),
                "{name:?}"
            );
        }
    }

    /// Reach, platform and helper by the spec; the clock too, as such a host is `Unreachable`.
    #[test]
    fn no_reach_platform_helper_or_clock_does_not_pass() {
        for name in [
            TestStepName::Reach,
            TestStepName::Platform,
            TestStepName::Helper,
            TestStepName::Clock,
        ] {
            assert!(
                !test_passed(&all_but(&TestStep::failed(name, "no"))),
                "{name:?}"
            );
            assert!(
                !test_passed(&all_but(&TestStep::warned(name, "no"))),
                "a warning does not stand in for {name:?}"
            );
        }
    }

    /// The ruling on a read that failed: it is not a missing tool or login, and it keeps the host
    /// out whichever step it is.
    #[test]
    fn a_step_that_failed_with_no_warning_does_not_pass_whichever_it_is() {
        for name in [TestStepName::Logins, TestStepName::Clones] {
            assert!(
                !test_passed(&all_but(&TestStep::failed(name, "no"))),
                "{name:?}"
            );
        }
    }

    /// A test stops at the first step that blocks, so what never ran does not pass.
    #[test]
    fn a_test_that_stopped_early_does_not_pass() {
        assert!(!test_passed(&[]));
        assert!(!test_passed(&[TestStep::passed(
            TestStepName::Reach,
            "fine"
        )]));
        let up_to_the_helper = &all_passed()[..3];
        assert!(!test_passed(up_to_the_helper), "the clock was not read");
    }

    #[test]
    fn the_next_step_is_the_first_one_not_there() {
        assert_eq!(TestStepName::next_after(&[]), Some(TestStepName::Reach));
        assert_eq!(
            TestStepName::next_after(&all_passed()[..2]),
            Some(TestStepName::Helper)
        );
        assert_eq!(TestStepName::next_after(&all_passed()), None);
    }

    #[test]
    fn the_steps_have_their_contract_names_in_order() {
        let names: Vec<_> = TestStepName::ALL
            .iter()
            .map(|name| serde_json::to_value(name).unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "reach", "platform", "helper", "clock", "claude", "gh", "logins", "clones"
            ]
        );
    }

    /// `clock_off` of a helper `millis` ahead of the controller.
    fn off_by(millis: i64) -> Option<i64> {
        let controller = 1_800_000_000_000;
        clock_off(
            &Timestamp::from_epoch_millis(controller),
            &Timestamp::from_epoch_millis(controller + millis),
        )
    }

    #[test]
    fn a_clock_45_s_off_is_within_the_limit() {
        assert_eq!(off_by(0), None);
        assert_eq!(off_by(45_000), None);
        assert_eq!(off_by(-45_000), None);
    }

    #[test]
    fn a_clock_46_s_off_is_over_it_either_way() {
        assert_eq!(off_by(46_000), Some(46));
        assert_eq!(off_by(-46_000), Some(46));
    }

    #[test]
    fn the_seconds_are_whole_ones_so_the_line_never_reads_under_the_limit() {
        assert_eq!(off_by(45_999), None);
        assert_eq!(off_by(120_400), Some(120));
    }

    fn host(name: &str, kind: HostKind) -> HostConfig {
        HostConfig {
            name: HostName::new(name).unwrap(),
            kind,
            settings: HostSettings::default(),
        }
    }

    fn wsl(name: &str, distro: &str) -> HostConfig {
        host(
            name,
            HostKind::Wsl {
                distro: distro.to_owned(),
            },
        )
    }

    fn reasons(hosts: Vec<HostConfig>) -> Vec<String> {
        HostList::new(hosts).unwrap_err().0
    }

    #[test]
    fn a_host_list_takes_exactly_one_local_host() {
        assert_eq!(
            reasons(vec![wsl("Ubuntu", "Ubuntu")]),
            ["the list has no local host"]
        );
        assert_eq!(
            reasons(vec![host("a", HostKind::Local), host("b", HostKind::Local)]),
            ["the list has 2 local hosts; it takes one"]
        );
        assert!(HostList::new(vec![wsl("Ubuntu", "Ubuntu"), host("a", HostKind::Local)]).is_ok());
    }

    #[test]
    fn a_host_list_names_each_host_once() {
        let list = vec![
            host("a", HostKind::Local),
            wsl("Ubuntu", "Ubuntu"),
            wsl("Ubuntu", "Debian"),
            wsl("Ubuntu", "Arch"),
        ];
        assert_eq!(reasons(list), ["two hosts are named Ubuntu"]);
    }

    #[test]
    fn a_wsl_distro_or_ssh_alias_is_not_empty_and_does_not_start_with_a_dash() {
        let list = vec![
            host("a", HostKind::Local),
            wsl("b", ""),
            wsl("c", "--exec"),
            host(
                "d",
                HostKind::Ssh {
                    alias: "-oProxyCommand=x".to_owned(),
                },
            ),
        ];
        assert_eq!(
            reasons(list),
            [
                "b: the WSL distro is empty",
                "c: the WSL distro starts with -: --exec",
                "d: the SSH alias starts with -: -oProxyCommand=x",
            ]
        );
    }

    #[test]
    fn an_ssh_alias_holds_no_whitespace() {
        let ssh = |name: &str, alias: &str| {
            host(
                name,
                HostKind::Ssh {
                    alias: alias.to_owned(),
                },
            )
        };
        let list = vec![
            host("a", HostKind::Local),
            ssh("b", "acme box"),
            ssh("c", "acme\tbox"),
            ssh("d", "acme-box"),
        ];
        assert_eq!(
            reasons(list),
            [
                "b: the SSH alias holds whitespace: acme box",
                "c: the SSH alias holds whitespace: acme\tbox",
            ]
        );
    }

    #[test]
    fn a_qa_address_is_one_word_of_letters_digits_dots_and_dashes() {
        let with = |name: &str, address: &str| HostConfig {
            settings: HostSettings {
                qa_address: Some(address.to_owned()),
                ..HostSettings::default()
            },
            ..host(name, HostKind::Local)
        };
        let local = |address: &str| vec![with("a", address)];
        for fits in ["box", "acme-box.tailnet-1.ts.net", "100.64.0.7"] {
            assert!(HostList::new(local(fits)).is_ok(), "{fits}");
        }
        for refused in [
            "a b", "-x", "", ".", "..", "...", ".-", "a_b", "a:1", "a/b", "b\u{f6}x",
        ] {
            assert_eq!(
                reasons(local(refused)),
                [format!(
                    "a: the QA address is not a host name, one word of letters, digits, . and - with a letter or digit, not led by -: {refused}"
                )],
                "{refused:?}"
            );
        }
    }

    #[test]
    fn no_qa_address_is_none_and_a_stored_host_without_the_key_reads_none() {
        let list = HostList::new(vec![host("a", HostKind::Local)]).unwrap();
        assert_eq!(list.as_slice()[0].settings.qa_address, None);
        let stored: HostSettings = serde_json::from_value(serde_json::json!({
            "claudePath": null, "ghPath": null, "cloneRoots": []
        }))
        .unwrap();
        assert_eq!(stored, HostSettings::default());
        assert_eq!(
            serde_json::to_value(&stored).unwrap()["qaAddress"],
            serde_json::Value::Null,
            "written as null, the same as the HUD's lists"
        );
        assert!(
            serde_json::to_value(&stored)
                .unwrap()
                .as_object()
                .unwrap()
                .contains_key("qaAddress")
        );
    }

    /// User-flow P3: each host runs 1 to 4 agents at once, 2 when a store names none.
    #[test]
    fn agents_at_once_out_of_range_is_invalid() {
        let stored: HostSettings = serde_json::from_value(serde_json::json!({
            "claudePath": null, "ghPath": null, "cloneRoots": []
        }))
        .unwrap();
        assert_eq!(stored.agents_at_once, 2);
        for agents in [1, 4] {
            let mut local = host("a", HostKind::Local);
            local.settings.agents_at_once = agents;
            assert!(HostList::new(vec![local]).is_ok(), "{agents}");
        }
        for agents in [0, 5] {
            let mut local = host("a", HostKind::Local);
            local.settings.agents_at_once = agents;
            let refusal = HostList::new(vec![local]).unwrap_err();
            assert_eq!(
                refusal.to_string(),
                format!("a: agents at once must be 1 to 4, not {agents}")
            );
        }
    }

    /// Bounded resources: builds at once and model calls at once are each 1 to 8, and the
    /// refusal names the one that is not; a store that names neither reads Auto and 4.
    #[test]
    fn a_limit_outside_one_to_eight_is_refused() {
        let stored: HostSettings = serde_json::from_value(serde_json::json!({
            "claudePath": null, "ghPath": null, "cloneRoots": []
        }))
        .unwrap();
        assert_eq!(stored.builds_at_once, None, "Auto");
        assert_eq!(stored.calls_at_once, 4);
        assert_eq!(HostSettings::default().builds_at_once, None);
        assert_eq!(HostSettings::default().calls_at_once, 4);
        for limit in [1, 8] {
            let mut local = host("a", HostKind::Local);
            local.settings.builds_at_once = Some(limit);
            local.settings.calls_at_once = limit;
            assert!(HostList::new(vec![local]).is_ok(), "{limit}");
        }
        for limit in [0, 9] {
            let mut local = host("a", HostKind::Local);
            local.settings.builds_at_once = Some(limit);
            assert_eq!(
                HostList::new(vec![local]).unwrap_err().to_string(),
                format!("a: builds at once must be Auto or 1 to 8, not {limit}")
            );
            let mut local = host("a", HostKind::Local);
            local.settings.calls_at_once = limit;
            assert_eq!(
                HostList::new(vec![local]).unwrap_err().to_string(),
                format!("a: model calls at once must be 1 to 8, not {limit}")
            );
        }
    }

    /// Bounded resources: Auto is the machine's memory over 4 GiB, at least 1 and at most 8,
    /// from its last room read; 2 before the first read. A number set wins over Auto.
    #[test]
    fn builds_at_once_auto_is_memory_over_four_gib() {
        const GIB: u64 = 1 << 30;
        let auto = HostSettings::default();
        assert_eq!(auto.builds_at_once_with(None), 2, "before the first read");
        assert_eq!(auto.builds_at_once_with(Some(16_000_000_000)), 3);
        assert_eq!(auto.builds_at_once_with(Some(16 * GIB)), 4);
        assert_eq!(auto.builds_at_once_with(Some(2 * GIB)), 1, "at least 1");
        assert_eq!(auto.builds_at_once_with(Some(0)), 1, "at least 1");
        assert_eq!(auto.builds_at_once_with(Some(128 * GIB)), 8, "at most 8");
        let set = HostSettings {
            builds_at_once: Some(5),
            ..HostSettings::default()
        };
        assert_eq!(set.builds_at_once_with(Some(4 * GIB)), 5);
        assert_eq!(set.builds_at_once_with(None), 5);
    }

    #[test]
    fn every_reason_is_one_line_of_the_refusal() {
        let refusal = HostList::new(vec![wsl("x", ""), wsl("x", "y")]).unwrap_err();
        assert_eq!(
            refusal.to_string(),
            "the list has no local host\ntwo hosts are named x\nx: the WSL distro is empty"
        );
        assert_eq!(refusal, HostListRefusal(refusal.0.clone()));
    }

    #[test]
    fn a_stored_list_that_breaks_a_rule_does_not_deserialize() {
        let wire = serde_json::json!([{"name": "Ubuntu", "kind": {"type": "wsl", "distro": "Ubuntu"},
            "settings": {"claudePath": null, "ghPath": null, "cloneRoots": []}}]);
        assert!(serde_json::from_value::<HostList>(wire).is_err());
    }

    #[test]
    fn a_first_start_has_the_local_host_with_the_clone_roots() {
        let roots = vec![PathBuf::from("/home/acme/Repositories")];
        let list = HostList::first_start(roots.clone());
        let [local] = list.as_slice() else {
            panic!("{list:?}");
        };
        assert_eq!(local.name, HostName::this_machine());
        assert_eq!(local.kind, HostKind::Local);
        assert_eq!(local.settings.clone_roots, roots);
        assert_eq!(list.get(&HostName::this_machine()), Some(local));
    }

    #[test]
    fn only_a_change_of_kind_needs_a_new_helper() {
        let local = host("a", HostKind::Local);
        let mut rooted = local.clone();
        rooted.settings.clone_roots.push(PathBuf::from("/r"));
        assert!(local.keeps_helper(&rooted));
        assert!(!wsl("a", "Ubuntu").keeps_helper(&wsl("a", "Debian")));
        assert!(!local.keeps_helper(&host("b", HostKind::Local)));
    }

    #[test]
    fn next_retry_is_5_15_60_then_300_seconds() {
        let schedule: Vec<Duration> = (0..6).map(next_retry).collect();
        let seconds = [5, 15, 60, 300, 300, 300].map(Duration::from_secs);
        assert_eq!(schedule, seconds);
        assert_eq!(next_retry(u32::MAX), Duration::from_secs(300));
    }

    #[test]
    fn a_host_name_has_1_to_64_characters_and_not_only_blanks() {
        assert!(HostName::new("acme-build").is_ok());
        assert!(HostName::new("é".repeat(MAX_HOST_NAME)).is_ok());
        assert!(HostName::new("x".repeat(MAX_HOST_NAME + 1)).is_err());
        assert!(HostName::new("").is_err());
        assert!(HostName::new("  ").is_err());
    }

    #[test]
    fn the_local_host_is_named_after_the_machine() {
        let name = HostName::this_machine();
        assert!(
            ["This Mac", "This PC", "This machine"].contains(&name.as_str()),
            "{name}"
        );
    }

    #[test]
    fn a_host_name_that_breaks_the_rule_does_not_deserialize() {
        assert!(serde_json::from_str::<HostName>(r#""""#).is_err());
        assert_eq!(
            serde_json::from_str::<HostName>(r#""globex""#).unwrap(),
            HostName::new("globex").unwrap()
        );
    }

    #[test]
    fn kinds_and_states_are_tagged_by_type_on_the_wire() {
        let wsl = HostKind::Wsl {
            distro: "Ubuntu".to_owned(),
        };
        assert_eq!(
            serde_json::to_value(&wsl).unwrap(),
            serde_json::json!({"type": "wsl", "distro": "Ubuntu"})
        );
        let down = HostState::Unreachable {
            since: Timestamp::new("2026-11-01T09:30:00.000Z").unwrap(),
            reason: "the helper exited".to_owned(),
        };
        assert_eq!(
            serde_json::to_value(&down).unwrap(),
            serde_json::json!({
                "type": "unreachable", "since": "2026-11-01T09:30:00.000Z",
                "reason": "the helper exited"
            })
        );
        assert_eq!(
            serde_json::to_value(HostState::OutOfDate {
                helper: "0.0.9".to_owned()
            })
            .unwrap()["type"],
            "out-of-date"
        );
    }

    /// `host` with "agents may run here" off.
    fn unticked(mut host: HostConfig) -> HostConfig {
        host.settings.agents = false;
        host
    }

    /// D4 (P5-R3): an untick removes a WSL or SSH machine, so the list refuses one with agents
    /// off.
    #[test]
    fn agents_false_on_a_wsl_or_ssh_host_is_invalid() {
        let ssh = host(
            "box",
            HostKind::Ssh {
                alias: "box".to_owned(),
            },
        );
        assert_eq!(
            reasons(vec![
                host("a", HostKind::Local),
                unticked(wsl("Ubuntu", "Ubuntu")),
                unticked(ssh),
            ]),
            ["untick removes Ubuntu", "untick removes box"]
        );
    }

    /// D4: Jarvis runs on the local machine, which stays listed with agents off.
    #[test]
    fn agents_false_on_the_local_host_is_valid() {
        let list = HostList::new(vec![
            unticked(host("a", HostKind::Local)),
            wsl("Ubuntu", "Ubuntu"),
        ])
        .unwrap();
        assert!(!list.as_slice()[0].settings.agents);
        // A stored host written before the flag may run agents.
        let stored: HostSettings =
            serde_json::from_value(serde_json::json!({"claudePath": null, "ghPath": null,
                "cloneRoots": []}))
            .unwrap();
        assert!(stored.agents);
    }

    fn signed_in(name: &str, ticked: bool, login: Option<&str>) -> GithubSignIn {
        GithubSignIn {
            name: HostName::new(name).unwrap(),
            ticked,
            login: login.map(str::to_owned),
        }
    }

    /// D5 (Review Focus 2): a machine the user ticks that is signed in to GitHub as another
    /// account than the ticked machines' one is refused with the two logins; the same account
    /// in another case, and a machine with no login read yet, are not.
    #[test]
    fn a_machine_signed_in_as_another_account_cannot_be_ticked() {
        let machines = [
            signed_in("Desktop", true, Some("reviewer-a")),
            signed_in("Ubuntu", true, Some("someone-else")),
            signed_in("Box", true, Some("Reviewer-A")),
            signed_in("New", true, None),
        ];
        let name = |text: &str| HostName::new(text).unwrap();
        assert_eq!(
            account_refusal(&machines, &name("Ubuntu")).as_deref(),
            Some("Ubuntu is signed in to GitHub as @someone-else; Jarvis uses @reviewer-a.")
        );
        assert_eq!(account_refusal(&machines, &name("Box")), None);
        assert_eq!(account_refusal(&machines, &name("New")), None);
        // The first ticked machine is judged against the others too: ticking it first in
        // order does not make its account the workspace's over theirs.
        let first = [
            signed_in("Desktop", true, Some("someone-else")),
            signed_in("Ubuntu", true, Some("reviewer-a")),
        ];
        assert!(account_refusal(&first, &name("Desktop")).is_some());
        // An unticked machine's sign-in is no account of the workspace.
        let unticked = [
            signed_in("Desktop", false, Some("someone-else")),
            signed_in("Ubuntu", true, Some("reviewer-a")),
        ];
        assert_eq!(account_refusal(&unticked, &name("Ubuntu")), None);
    }

    /// D5: the workspace's account is the first ticked machine's that is signed in; each
    /// machine's fit says `same`, `other` (with both logins) or `none` with no login.
    #[test]
    fn the_workspace_account_is_the_first_ticked_machines_login() {
        let machines = [
            signed_in("Desktop", false, Some("unticked-one")),
            signed_in("Laptop", true, None),
            signed_in("Ubuntu", true, Some("reviewer-a")),
            signed_in("Box", true, Some("someone-else")),
        ];
        assert_eq!(workspace_account(&machines), Some("reviewer-a"));
        let fit = |text: &str| account_fit(&machines, &HostName::new(text).unwrap());
        assert_eq!(fit("Ubuntu"), AccountFit::Same);
        assert_eq!(fit("Laptop"), AccountFit::None);
        assert_eq!(
            fit("Box"),
            AccountFit::Other {
                login: "someone-else".to_owned(),
                workspace: "reviewer-a".to_owned()
            }
        );
        assert_eq!(fit("Gone"), AccountFit::None);
        assert_eq!(workspace_account(&machines[..2]), None);
    }

    /// D5, Review Focus 4: `hosts.set` judges only the machines it ticks: one ticked before
    /// whose login changed since is held at its starts, not refused, so the user can still
    /// change any other setting.
    #[test]
    fn only_a_machine_the_list_newly_ticks_is_refused() {
        let before = [host("Desktop", HostKind::Local), wsl("Ubuntu", "Ubuntu")];
        let machines = [
            signed_in("Desktop", true, Some("reviewer-a")),
            signed_in("Ubuntu", true, Some("someone-else")),
            signed_in("Debian", true, Some("someone-else")),
        ];
        assert_eq!(
            tick_refusals(&before, &machines),
            ["Debian is signed in to GitHub as @someone-else; Jarvis uses @reviewer-a."]
        );
        let local_off = [
            unticked(host("Desktop", HostKind::Local)),
            wsl("Ubuntu", "Ubuntu"),
        ];
        let ticks_local = [
            signed_in("Desktop", true, Some("someone-else")),
            signed_in("Ubuntu", true, Some("reviewer-a")),
        ];
        assert_eq!(
            tick_refusals(&local_off, &ticks_local),
            ["Desktop is signed in to GitHub as @someone-else; Jarvis uses @reviewer-a."]
        );
    }

    /// P5-C7 (§10 rule 4): while two ticked machines' GitHub logins disagree the workspace has
    /// no account: one line names every login, in order; the same login in another case, an
    /// unticked machine and a machine with no login read do not count.
    #[test]
    fn two_ticked_logins_that_disagree_name_both() {
        let agree = [
            signed_in("Desktop", true, Some("reviewer-a")),
            signed_in("Ubuntu", true, Some("Reviewer-A")),
            signed_in("Old", false, Some("someone-else")),
            signed_in("New", true, None),
        ];
        assert_eq!(accounts_disagree(&agree), None);
        let two = [
            signed_in("Desktop", true, Some("reviewer-b")),
            signed_in("Ubuntu", true, Some("reviewer-a")),
        ];
        assert_eq!(
            accounts_disagree(&two).as_deref(),
            Some(
                "Machines are signed in to GitHub as @reviewer-b and @reviewer-a: sign them in to one account"
            )
        );
        let three = [
            signed_in("Desktop", true, Some("a")),
            signed_in("Ubuntu", true, Some("b")),
            signed_in("Box", true, Some("c")),
            signed_in("Pi", true, Some("B")),
        ];
        assert_eq!(
            accounts_disagree(&three).as_deref(),
            Some("Machines are signed in to GitHub as @a, @b and @c: sign them in to one account")
        );
    }
    /// P5-R39: a POSIX path on a machine is joined with `/` only; another by the native rule.
    #[test]
    fn a_path_on_a_machine_is_joined_by_its_own_rule() {
        use std::path::Path;
        let joined = super::path_on(Path::new("/home/dev"), ".local/share/x");
        assert_eq!(joined.to_str(), Some("/home/dev/.local/share/x"));
        let trailing = super::path_on(Path::new("/Users/dev/"), "code/api");
        assert_eq!(trailing.to_str(), Some("/Users/dev/code/api"));
        let native = super::path_on(Path::new("base"), "name");
        assert_eq!(native, Path::new("base").join("name"));
    }
}
