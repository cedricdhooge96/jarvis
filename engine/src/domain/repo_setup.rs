//! A repository's Setup (user-flow spec §5.3, §7, §10 rule 1): how Jarvis works in one
//! repository, one row per value: install, checks, parts, dev server, files to copy, PR
//! template, the PR text rows (the title pattern and the checks on PR text, issue #32; the
//! footer line `prFooter`, issue #130), the branch name pattern (issue #89), reviewers, the
//! board (its words and fields), since user-flow P2 the permission mode and the allow list,
//! since issue #84 the QA readiness check (`qaReady`, [`QaReadyCheck`], a machine row: it
//! names a file Jarvis reads), and since issue #83 the server environment values
//! (`serverEnv`, [`ServerEnvValue`]) and the fixed QA port (`qaPort`), both machine rows
//! (`qa_port`; the fixed port is never a Worker port), and since issue #85 the production
//! preview (`previewServer`, [`PreviewServer`], a machine row: its build and start commands,
//! which serve a QA plan that needs a production build, `qa_preview`). The
//! step-shaped rows (merge method, merge ask, when to
//! plan, the cherry-pick rule, the design check, the hand-off rule, the user's own instructions
//! and the Review step) moved into their steps in user-flow P4 (`flow`; the store's schema 9
//! migration moved each stored value). A stored `copilot` row (schema 6 and before) reads as a
//! Review step with the PR bot Copilot ([`review_of_copilot`]), which the same migration moves.
//!
//! The layers, read by [`setup_of`], the one seam every rule calls: the built-in defaults
//! ([`ResolvedSetup::defaults`], the shared `fixtures/repo-setup.json`), then My defaults'
//! permission mode and allow list (`myDefault`, user-flow P4), then the repository's confirmed
//! proposal ([`RepoEntry::proposal`], each row with its own [`SetupSource`]: `found` in a file
//! or `proposed` by the setup call, Decision D2; a proposal's allow list starts from My
//! defaults' list, so it never hides it, D16), then the newest taken `repoSetup` inbox doc of
//! the repository, whose rows read `setHere`. A null row of a doc is "back to the layer below"
//! (Reset). A proposal that is not confirmed sets nothing.
//!
//! Every engine rule reads it (user-flow P1 Task 5; the profiles are gone since Task 6):
//! [`setup_of`] (user-flow P3 deleted the batch's Copilot toggle, R20), whether cards move
//! ([`ResolvedSetup::moves_cards`]: with a board, Ruling R19; the default has none) and the
//! board's fields a rating reads (Ruling R20). Each allow list entry must be one
//! (`allow_list::valid_entry`; [`RepoSetup::refusal`]). A resolved Setup's allow list is the one
//! shown and granted, with Ask mode's baseline (`allow_list::shown`, D11); the list as the
//! newest layer stores it is [`stored_allow_list`] (Ruling R43: what a doc writes back). A
//! remote device's doc may not change a row of [`MACHINE_ROWS`] ([`resets_the_commands`]): the
//! commands, the permission mode, the allow list and the Tie are the desktop's (Rulings R2,
//! R14, R16; user-flow P5, D10), unless the desktop's switch lets paired devices change them
//! (issue #10, `remote_edit`; [`machine_rows_changed`] names what such a doc changed).
//!
//! The row `machines` (user-flow P5, D10, P5-R5) is the repository's **Tie**: the machines it
//! runs on and their order, [`MachineTie`], `All` by default (every ticked machine in host
//! order, today's way). Only a `repoSetup` doc sets it: never a proposal, a flow file or My
//! defaults, since a machine's name means nothing elsewhere. Its rules: [`tied_machines`] (the
//! machines a Tie runs on now, an `Order` of gone machines none), [`drop_machine`] and
//! [`ties_without`] (the docs a `hosts.set` that removes a machine writes in its commit), and
//! a new empty `Order` refused ([`new_empty_tie`], P5-C12, review M5). [`RepoAccess`], the push
//! right read at connect (D13, [`RepoAccess::of`] GitHub's `viewerPermission`), is kept on the
//! [`RepoEntry`] and is the snapshot's `repos[].access` (P5 Task 6). Pick from GitHub's list
//! (`github.repos`, C10) is [`choices`] of the viewer's [`ListedRepo`]s: archived ones left
//! out, a query kept by its `owner/name`, each [`RepoChoice`] saying whether the user may push.
//!
//! This module also owns [`Command`], a repository command run with no shell (a long dash or a
//! curly quote typed in is refused; one stored before still reads, as stored, and a new layer
//! that holds it is refused, issue #11), and the
//! [`DevServer`] it starts (moved from `dispatch`), the whole repository's or a Part's
//! ([`DevServerAt`], issue #7): which servers a Setup runs ([`ResolvedSetup::dev_servers`]),
//! the Parts whose servers a change's manual QA uses ([`ResolvedSetup::qa_parts`], the Parts it
//! touches; every Part's while the change is not read) and the servers of such a QA
//! ([`ResolvedSetup::qa_servers`], the whole repository's first), and the ports a Worker's start
//! may take ([`ResolvedSetup::worker_ports`]: the whole repository's server's, then each
//! Part's, as which Part a change touches is not known at the start). Each server has its own
//! start timeout (issue #9, [`DevServer::start_timeout`], 5 to 600 s, 30 s when a Setup names
//! none), and a start that fails or times out names the last lines it printed
//! ([`with_last_output`]). Where a repository's Setup stands
//! ([`SetupState`]) is `HudState.repos`, the published state; the snapshot's `repos` view is
//! built from it in `protocol/`.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use ts_rs::TS;

use super::HudState;
use super::ai_reviewer::AiReviewer;
use super::allow_list::{AllowError, shown, valid_entry};
use super::board::StatusWords;
use super::host::{HostName, Machine};
use super::ids::{InboxId, RepoName, Timestamp};
use super::inbox::{InboxDoc, newest_of_each_repository};
use super::qa_port::{ServerEnvValue, env_refusal, port_refusal};
use super::qa_preview::PreviewServer;
use super::qa_ready::QaReadyCheck;
use super::rating::CopilotRule;
use super::review::{ReviewSetup, ReviewerSpec};

/// The ports above `workerPorts` a Worker may take: the 16 the Worker side reads (Task 15).
pub(crate) const WORKER_PORTS: u16 = 16;

/// The signs a [`Command`] refuses: each means something only to a shell, and a command runs
/// with none (D19).
const SHELL_SIGNS: [char; 10] = [';', '&', '|', '<', '>', '`', '$', '(', ')', '\n'];

/// The long dashes a [`Command`] refuses (issue #11): the em dash and the en dash, which a
/// Mac's smart dashes make of a typed `--`.
const LONG_DASHES: [char; 2] = ['\u{2014}', '\u{2013}'];

/// The curly quotes a [`Command`] refuses (issue #11), which a Mac's smart quotes make of a
/// typed `'` or `"`.
const CURLY_QUOTES: [char; 4] = ['\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}'];

/// Why a text is no [`Command`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CommandError {
    /// The text has no word.
    #[error("it is empty")]
    Empty,
    /// The text holds a quote, which only a shell reads.
    #[error("quotes are not supported")]
    Quote,
    /// The text holds a newline: one command is one line.
    #[error("a command is one line")]
    Newline,
    /// The text holds a sign only a shell reads.
    #[error("`{0}` is a shell sign, and the command runs with no shell")]
    ShellSign(char),
    /// The text holds a long dash (U+2014 or U+2013), which the program would get in place of
    /// `--` (issue #11).
    #[error("a long dash: use two hyphens (--)")]
    LongDash,
    /// The text holds a curly quote (U+2018, U+2019, U+201C or U+201D), which the program
    /// would get as it is (issue #11).
    #[error("a curly quote: use a straight one")]
    CurlyQuote,
}

impl CommandError {
    /// The smart dash or quote `text` holds, which a Mac's text field puts in place of what
    /// was typed (issue #11): a long dash first.
    fn smart_mark(text: &str) -> Option<Self> {
        if text.contains(LONG_DASHES) {
            Some(Self::LongDash)
        } else if text.contains(CURLY_QUOTES) {
            Some(Self::CurlyQuote)
        } else {
            None
        }
    }
}

/// A repository command (an install, a check, a dev server): its program and arguments, run
/// with no shell. On the wire it is its text, the words joined by one space.
#[derive(Debug, Clone, PartialEq, Eq, Hash, TS)]
#[ts(export, type = "string")]
pub struct Command(Vec<String>);

impl Command {
    /// The command `text` names: its words, split on whitespace.
    ///
    /// # Errors
    ///
    /// [`CommandError::Newline`] for a newline, [`CommandError::Quote`] for a quote,
    /// [`CommandError::LongDash`] for a long dash, [`CommandError::CurlyQuote`] for a curly
    /// quote, [`CommandError::ShellSign`] for any of `` ; & | < > ` $ ( ) ``, and
    /// [`CommandError::Empty`] for a text with no word.
    pub fn parse(text: &str) -> Result<Self, CommandError> {
        Self::read(text, Marks::Refused)
    }

    /// Why this command needs a fix though it was read (issue #11): a long dash or a curly
    /// quote, which a command stored before they were refused may hold ([`Deserialize`]
    /// reads it as it was stored); none for a command [`Command::parse`] takes.
    #[must_use]
    pub fn refusal(&self) -> Option<CommandError> {
        self.0
            .iter()
            .find_map(|word| CommandError::smart_mark(word))
    }

    /// The command `text` names, its smart marks refused or read as they are.
    fn read(text: &str, marks: Marks) -> Result<Self, CommandError> {
        if text.contains(['\n', '\r']) {
            return Err(CommandError::Newline);
        }
        if text.contains(['"', '\'']) {
            return Err(CommandError::Quote);
        }
        if marks == Marks::Refused
            && let Some(mark) = CommandError::smart_mark(text)
        {
            return Err(mark);
        }
        if let Some(sign) = text.chars().find(|c| SHELL_SIGNS.contains(c)) {
            return Err(CommandError::ShellSign(sign));
        }
        let words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
        if words.is_empty() {
            return Err(CommandError::Empty);
        }
        Ok(Self(words))
    }

    /// The program and its arguments.
    #[must_use]
    pub fn words(&self) -> &[String] {
        &self.0
    }
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join(" "))
    }
}

impl Serialize for Command {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// Whether [`Command::read`] refuses a long dash and a curly quote (issue #11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marks {
    /// Refused: a command typed or proposed now ([`Command::parse`]).
    Refused,
    /// Read as they are: a command stored before they were refused, so the store opens; a new
    /// doc that holds one is refused by its own rule ([`RepoSetup::refusal`],
    /// `flow::refusals`), and [`Command::refusal`] says why it needs a fix.
    Kept,
}

/// A command on the wire or in the store: read with its smart marks kept ([`Marks::Kept`]),
/// every other rule of [`Command::parse`] holding.
impl<'de> Deserialize<'de> for Command {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::read(&text, Marks::Kept)
            .map_err(|error| serde::de::Error::custom(format!("{text}: {error}")))
    }
}

/// How long a dev server has to listen on its port when its Setup names no start timeout
/// (issue #9: the fixed wait before it), in seconds.
pub const START_TIMEOUT_DEFAULT_SECS: u16 = 30;

/// The start timeouts a dev server may have, in seconds (issue #9): from 5 s, as a server that
/// listens sooner needs no less, to 10 minutes, past which a start that waits is lost work.
pub const START_TIMEOUT_SECS: std::ops::RangeInclusive<u16> = 5..=600;

/// The serde default of [`DevServer::start_timeout_secs`]: a Setup stored, or a doc sent,
/// before it existed.
const fn start_timeout_default() -> u16 {
    START_TIMEOUT_DEFAULT_SECS
}

/// A dev server (D19): its command, the port it listens on, the first of the 16 ports its
/// Workers take, and how long a start waits for it to listen (issue #9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct DevServer {
    /// The command that starts it.
    pub command: Command,
    /// The port the server listens on.
    pub port: u16,
    /// The first Worker port.
    pub worker_ports: u16,
    /// How long a start waits for it to listen, in seconds ([`START_TIMEOUT_SECS`]); 30 when
    /// left out ([`START_TIMEOUT_DEFAULT_SECS`]).
    #[serde(default = "start_timeout_default")]
    pub start_timeout_secs: u16,
}

impl DevServer {
    /// The Worker ports: `worker_ports` and the 15 above it.
    #[must_use]
    pub fn worker_range(&self) -> Vec<u16> {
        (self.worker_ports..self.worker_ports.saturating_add(WORKER_PORTS)).collect()
    }

    /// How long a start waits for it to listen on its port.
    #[must_use]
    pub fn start_timeout(&self) -> std::time::Duration {
        std::time::Duration::from_secs(u64::from(self.start_timeout_secs))
    }

    /// Why its start timeout is refused, when it is outside [`START_TIMEOUT_SECS`]; `part`
    /// the folder of the Part it belongs to.
    fn refusal(&self, part: Option<&str>) -> Option<SetupRefusal> {
        (!START_TIMEOUT_SECS.contains(&self.start_timeout_secs)).then(|| {
            SetupRefusal::StartTimeout {
                part: part.map(str::to_owned),
                secs: self.start_timeout_secs,
            }
        })
    }
}

/// The most lines of a failed start's output its reason names ([`with_last_output`]).
const LAST_OUTPUT_LINES: usize = 5;

/// The most characters of one such line.
const LAST_OUTPUT_LINE_CHARS: usize = 200;

/// A terminal's colour and cursor codes (`ESC [ … letter`), which a server such as Quarkus
/// prints and a reason drops.
#[expect(
    clippy::expect_used,
    reason = "a fixed pattern; the tests compile it on every run"
)]
static TERMINAL_CODE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]").expect("a valid pattern")
});

/// Why a dev server did not start, `reason`, with the last lines it printed (`output`: its
/// stdout and stderr interleaved as read, issue #9, as Maven writes its errors to stdout), on
/// one line: `<reason>; last output: <line> | <line>`, its last [`LAST_OUTPUT_LINES`] lines
/// that are not blank, each cut to [`LAST_OUTPUT_LINE_CHARS`] characters, terminal codes and a
/// line that holds a secret (`tools::redact`) left out. `reason` alone when none is left.
#[must_use]
pub fn with_last_output(reason: &str, output: &str) -> String {
    let lines: Vec<String> = output
        .split(['\n', '\r'])
        .map(|line| TERMINAL_CODE.replace_all(line, ""))
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.is_empty())
        .filter_map(|line| super::tools::redact(&line))
        .collect();
    let last: Vec<String> = lines[lines.len().saturating_sub(LAST_OUTPUT_LINES)..]
        .iter()
        .map(
            |line| match line.char_indices().nth(LAST_OUTPUT_LINE_CHARS) {
                Some((at, _)) => format!("{}…", &line[..at]),
                None => line.clone(),
            },
        )
        .collect();
    if last.is_empty() {
        reason.to_owned()
    } else {
        format!("{reason}; last output: {}", last.join(" | "))
    }
}

/// One part of a monorepo (a workspace, a package, an app): its folder, its own checks, and
/// its own dev server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct Part {
    /// The part's folder, relative to the repository's root.
    pub path: String,
    /// The checks a change in the part runs.
    pub checks: Vec<Command>,
    /// The part's dev server; none when it has none.
    pub dev_server: Option<DevServer>,
}

/// A dev server of a Setup and whose it is (issue #7): the whole repository's (`part` none) or
/// the Part's at the folder `part`. Engine-only: what the Run's I/O starts, watches and names
/// in a reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevServerAt {
    /// The Part's folder; none: the whole repository's server.
    pub part: Option<String>,
    /// The server.
    pub server: DevServer,
}

impl DevServerAt {
    /// Why it did not start, `reason`, with the Part it belongs to: "<reason> (the part
    /// <folder>)"; the whole repository's reason as it is.
    #[must_use]
    pub fn why(&self, reason: &str) -> String {
        match &self.part {
            Some(part) => format!("{reason} (the part {part})"),
            None => reason.to_owned(),
        }
    }
}

/// Who reviews the PR the engine opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub enum Reviewers {
    /// The repository's code owners: GitHub requests the owners of the files a PR changes when
    /// it opens ready for review, and the engine requests none of them itself (issue #8).
    Codeowners,
    /// These logins.
    Logins {
        /// The reviewers' logins.
        logins: Vec<String>,
    },
    /// Nobody.
    None,
}

/// A repository's board (Rulings R19, R20): the Status words the engine moves its cards to
/// (the claim, On Hold, done) and reads a Status by, and the project fields a rating reads of
/// an Item's card (such as `Size`, `Release`). A Setup with no board moves no card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct Board {
    /// The Status words.
    pub words: StatusWords,
    /// The project fields a rating reads, in order; none when absent.
    #[serde(default)]
    pub fields: Vec<String>,
}

/// The Board words proposed from a project's Status `options` (issue #30): each of In Progress,
/// In Review, On Hold and Done is the option whose name is that word in any case, spacing or
/// dash (`In progress`, `in-review`), written as the option is, so a card move finds it; a word
/// the project lacks keeps the default; none when no option is one of the four. No project
/// field is proposed.
#[must_use]
pub(crate) fn board_from_options(options: &[String]) -> Option<Board> {
    let squeezed = |word: &str| -> String {
        word.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let defaults = StatusWords::default();
    let mut found = false;
    let mut word = |default: &str| -> String {
        let wanted = squeezed(default);
        options
            .iter()
            .find(|option| squeezed(option) == wanted)
            .map_or_else(
                || default.to_owned(),
                |option| {
                    found = true;
                    option.clone()
                },
            )
    };
    let words = StatusWords {
        done: word(&defaults.done),
        in_progress: word(&defaults.in_progress),
        in_review: word(&defaults.in_review),
        hold: word(&defaults.hold),
    };
    found.then(|| Board {
        words,
        fields: Vec::new(),
    })
}

impl Board {
    /// Whether a Status word or a field name is blank: no card has such a Status or field.
    fn has_a_blank(&self) -> bool {
        let words = &self.words;
        [
            &words.done,
            &words.in_progress,
            &words.in_review,
            &words.hold,
        ]
        .into_iter()
        .chain(&self.fields)
        .any(|word| word.trim().is_empty())
    }
}

/// How the agent's tool calls are let through (user-flow spec §5.5 PERMISSION, board 3.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PermissionMode {
    /// Safe auto: the agent tool's own safety check lets normal work through (the default).
    SafeAuto,
    /// Ask for every command: file edits go through, any other command comes as a card (F7).
    Ask,
}

/// How an Allow list entry matches a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AllowMatch {
    /// The command is exactly the entry.
    Exact,
    /// The command starts with the entry's words.
    Prefix,
}

/// Where one Allow list entry comes from (Ruling R10): each entry shows its own chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AllowSource {
    /// The setup detection proposed it (the install, a check): it grants nothing until ticked.
    Proposed,
    /// Ask mode's baseline (D11, `allow_list::baseline`): granted by itself, shown DEFAULT.
    Baseline,
    /// The user typed it, or added it from a permission card.
    SetHere,
}

/// One entry of a repository's Allow list: a command granted by itself, with no card. A
/// `repoSetup` doc names each entry's `source` (Ruling R24: a doc without one is refused,
/// [`RepoSetup::refusal`]); an entry stored before its `source` (protocol 8 before Ruling R10)
/// still reads, as `setHere` when granted, `proposed` when not.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct AllowEntry {
    /// The command, or its first words.
    pub text: String,
    /// Exact or prefix.
    #[serde(rename = "match")]
    #[ts(rename = "match")]
    pub match_: AllowMatch,
    /// Whether the user ticked it: a proposed entry grants nothing until then. A `baseline`
    /// entry not ticked is a baseline entry the user removed; a `baseline` entry grants nothing
    /// by itself (`allow_list::shown`).
    pub granted: bool,
    /// Where it comes from.
    pub source: AllowSource,
    /// Whether it was read with no `source`: only a stored entry may be (Ruling R24). Not on
    /// the wire, and not part of the entry's value.
    #[serde(skip)]
    #[ts(skip)]
    read_without_source: bool,
}

impl AllowEntry {
    /// An entry of `text`, matched by `match_`, ticked when `granted`, from `source`.
    #[must_use]
    pub fn new(text: String, match_: AllowMatch, granted: bool, source: AllowSource) -> Self {
        Self {
            text,
            match_,
            granted,
            source,
            read_without_source: false,
        }
    }

    /// Whether `other` names the same command the same way (its text and its match).
    #[must_use]
    pub fn same_command(&self, other: &Self) -> bool {
        self.text == other.text && self.match_ == other.match_
    }
}

impl PartialEq for AllowEntry {
    /// The entry's value: its text, match, tick and source.
    fn eq(&self, other: &Self) -> bool {
        self.same_command(other) && self.granted == other.granted && self.source == other.source
    }
}

impl Eq for AllowEntry {}

impl<'de> Deserialize<'de> for AllowEntry {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        /// The entry as stored: `source` may be absent.
        #[derive(Deserialize)]
        struct Stored {
            text: String,
            #[serde(rename = "match")]
            match_: AllowMatch,
            granted: bool,
            #[serde(default)]
            source: Option<AllowSource>,
        }
        let stored = Stored::deserialize(deserializer)?;
        let source = stored.source.unwrap_or(if stored.granted {
            AllowSource::SetHere
        } else {
            AllowSource::Proposed
        });
        Ok(Self {
            read_without_source: stored.source.is_none(),
            ..Self::new(stored.text, stored.match_, stored.granted, source)
        })
    }
}

/// The design check: whether it runs, and where the design system is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct DesignCheck {
    /// Whether the design check runs on the repository's PRs.
    pub check: bool,
    /// The design system's place, such as a package or a file; none when not named.
    pub system: Option<String>,
}

/// One layer's rows of a repository's Setup: a `repoSetup` doc's, or a proposal's. A `null`
/// row sets nothing: the layer below holds (in a doc, that is Reset). A row the layer names in
/// `cleared` is none at this layer, whatever the layer below holds (Ruling R6): only a row
/// whose value may be none ([`SetupRow::may_be_cleared`]), and never one the layer also sets
/// ([`RepoSetup::refusal`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct RepoSetup {
    /// The install command, which the Checks step runs before the checks (D6).
    pub install: Option<Command>,
    /// The whole repository's checks.
    pub checks: Option<Vec<Command>>,
    /// The parts of a monorepo.
    pub parts: Option<Vec<Part>>,
    /// The whole repository's dev server.
    pub dev_server: Option<DevServer>,
    /// The ignored files a new worktree takes from the clone, a line of the implement prompt
    /// (D6).
    pub files_to_copy: Option<Vec<String>>,
    /// The PR template's path.
    pub pr_template: Option<String>,
    /// The PR title rule (issue #32): a regular expression the PR's title must match before
    /// the PR opens (`publish::title_misfit`). Absent when the layer does not set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub pr_title_pattern: Option<String>,
    /// The checks on the PR text (issue #32): the names of the CI checks about the PR's title
    /// or body, whose red asks the Worker for its PR text and edits the PR, never a code
    /// round (`follow::Fix::PrText`). Absent when the layer does not set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub pr_text_checks: Option<Vec<String>>,
    /// The PR footer line (issue #130, `pr_template::fit`): the line every PR body Jarvis opens
    /// or edits ends with, in place of the PR template's footer line. Absent when the layer
    /// does not set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub pr_footer: Option<String>,
    /// The branch name pattern (issue #89, `branch_name`): the name of each Item's own branch,
    /// such as `{type}/{issue}-{slug}`. Absent when the layer does not set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub branch_pattern: Option<String>,
    /// The QA readiness check (issue #84, `qa_ready`): the request that must work before the
    /// QA card says the server is ready. Absent when the layer does not set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub qa_ready: Option<QaReadyCheck>,
    /// The environment values a Worker's dev server runs with (issue #83, `qa_port`): each
    /// value's `{port}` is the server's port. Absent when the layer does not set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub server_env: Option<Vec<ServerEnvValue>>,
    /// "QA needs a fixed port" (issue #83, `qa_port`): the QA serves one Item at a time on this
    /// port. Absent when the layer does not set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub qa_port: Option<u16>,
    /// The production preview (issue #85, `qa_preview`): how a Worker serves a production
    /// build for a QA plan that needs one. Absent when the layer does not set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub preview_server: Option<PreviewServer>,
    /// Who reviews the PR.
    pub reviewers: Option<Reviewers>,
    /// The board: its Status words and the project fields a rating reads.
    pub board: Option<Board>,
    /// How the agent's tool calls are let through.
    pub permission_mode: Option<PermissionMode>,
    /// The commands granted by themselves.
    pub allow_list: Option<Vec<AllowEntry>>,
    /// The Tie: the machines the repository runs on, in order (user-flow P5, D10). Only a
    /// `repoSetup` doc's layer sets it. Absent when the layer does not set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub machines: Option<MachineTie>,
    /// The rows this layer sets to none; absent when it clears none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<SetupRow>>")]
    pub cleared: Vec<SetupRow>,
}

/// Why a layer's rows break a rule of the Setup.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SetupRefusal {
    /// The layer clears a row whose value is never none.
    #[error("{} cannot be cleared: set its value", .0.name())]
    NotClearable(SetupRow),
    /// The layer both sets and clears a row.
    #[error("{} is both set and cleared", .0.name())]
    SetAndCleared(SetupRow),
    /// A board's Status word or project field is blank.
    #[error("board words and fields cannot be blank")]
    BlankBoardWord,
    /// An allow list entry is no entry (`allow_list::valid_entry`): a `*` would be a wildcard
    /// in the agent's rules.
    #[error("allowList entry {text:?}: {why}")]
    AllowEntry {
        /// The entry's text.
        text: String,
        /// Why it is refused.
        why: AllowError,
    },
    /// An allow list entry names no `source` (Ruling R24): only a stored one may.
    #[error("allowList entry {0:?} has no source")]
    AllowEntryWithoutSource(String),
    /// A Tie `Order` that names no machine (P5-C12): it never means `All`.
    #[error("Pick at least one machine, or All")]
    EmptyTie,
    /// A PR title pattern that is no regular expression (issue #32), with the parser's words.
    #[error("the PR title pattern is no regular expression: {0}")]
    TitlePattern(String),
    /// A check on the PR text that is blank (issue #32).
    #[error("a check on the PR text cannot be blank")]
    BlankTextCheck,
    /// A PR footer line that is blank or more than one line (issue #130).
    #[error("the PR footer is one line of text")]
    PrFooter,
    /// A branch name pattern that is none (issue #89, `branch_name::pattern_refusal`).
    #[error("the branch name pattern {0}")]
    BranchPattern(String),
    /// A QA readiness check that is none (issue #84, `QaReadyCheck::refusal`).
    #[error("the QA readiness check: {0}")]
    QaReady(String),
    /// Server environment values that are none (issue #83, `qa_port::env_refusal`).
    #[error("the server environment values: {0}")]
    ServerEnv(String),
    /// A fixed QA port that is none (issue #83, `qa_port::port_refusal`), or the own port of a
    /// dev server of the same layer.
    #[error("the fixed QA port: {0}")]
    QaPort(String),
    /// A dev server's start timeout outside [`START_TIMEOUT_SECS`] (issue #9), the whole
    /// repository's or the Part's at the folder `part`.
    #[error(
        "the dev server's start timeout is {} to {} s, not {secs}{}",
        START_TIMEOUT_SECS.start(),
        START_TIMEOUT_SECS.end(),
        part.as_ref().map(|part| format!(" (the part {part})")).unwrap_or_default()
    )]
    StartTimeout {
        /// The Part's folder; none: the whole repository's server.
        part: Option<String>,
        /// The refused timeout, in seconds.
        secs: u16,
    },
    /// A command that holds a long dash or a curly quote (issue #11): a stored one written
    /// back, or one sent past the HUD's own check. `what` names it as the HUD does ("the
    /// install", "check 2", "the dev server's command", "part 1's check 1", "part 1's
    /// command").
    #[error("{what}: {why}")]
    Command {
        /// Which command of the layer.
        what: String,
        /// Why it is refused.
        why: CommandError,
    },
}

/// Why a remote device's `repoSetup` doc that changes the Tie is refused (user-flow P5, D10):
/// the machines a repository runs on are the desktop's.
pub const TIE_AT_THE_DESKTOP: &str =
    "changing the machines a repository runs on is done at the desktop";

/// A repository's Tie (user-flow P5, D10, P5-R5): the machines it runs on and their order.
/// `{kind: "all"}` or `{kind: "order", machines: [...]}` on the wire.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", content = "machines", rename_all = "camelCase")]
#[ts(export)]
pub enum MachineTie {
    /// Every ticked machine, in host order: today's way, the default.
    #[default]
    All,
    /// These machines, in this order. One whose machines are all gone, unticked or down runs
    /// nowhere: it never falls back to `All`.
    Order(Vec<HostName>),
}

/// The machines `tie` runs a repository's work on, in its order (D10, P5-R5): `All`, every
/// ticked machine of `machines` (the list, in the user's order) that is up; an `Order`, each of
/// its machines that is listed, ticked and up, in the Tie's order. An `Order` whose machines
/// are all gone, unticked or down gives none: it never falls back to `All`.
#[must_use]
pub(crate) fn tied_machines(tie: &MachineTie, machines: &[Machine]) -> Vec<HostName> {
    let takes = |machine: &&Machine| machine.ticked && machine.up;
    match tie {
        MachineTie::All => machines
            .iter()
            .filter(takes)
            .map(|machine| machine.name.clone())
            .collect(),
        MachineTie::Order(names) => names
            .iter()
            .filter(|name| {
                machines
                    .iter()
                    .filter(takes)
                    .any(|machine| machine.name == **name)
            })
            .cloned()
            .collect(),
    }
}

/// The one machine the Tie `All` clones a repository on (P5-R33, A9): when no machine of
/// `machines` holds its clone (`holds`), ticked or not, up or down, the first ticked machine in
/// order that is up; none when any holds one (its Items wait for that machine, and no second
/// copy appears elsewhere) or none is ticked and up. An `Order` clones by its own rule.
#[must_use]
pub(crate) fn all_clones_on(
    machines: &[Machine],
    holds: impl Fn(&HostName) -> bool,
) -> Option<HostName> {
    if machines.iter().any(|machine| holds(&machine.name)) {
        return None;
    }
    tied_machines(&MachineTie::All, machines).into_iter().next()
}

/// `tie` without the machine `gone` (D10: removing a machine drops it from every Tie). `All`
/// stays `All`; an `Order` keeps its other machines in their order, and may be left empty
/// (its Items wait: "no machine of this repository is up").
#[must_use]
pub(crate) fn drop_machine(tie: &MachineTie, gone: &HostName) -> MachineTie {
    match tie {
        MachineTie::All => MachineTie::All,
        MachineTie::Order(names) => {
            MachineTie::Order(names.iter().filter(|name| *name != gone).cloned().collect())
        }
    }
}

/// The `repoSetup` docs a `hosts.set` that removes the machines `gone` writes, taken at `now`
/// in the same commit (D10): for each repository whose newest taken doc ties it to one of
/// them, that doc's rows with the machines dropped ([`drop_machine`]), under the id
/// `<now ms>-repoSetup-tie-<owner>--<name>`. None when no Tie names a gone machine.
#[must_use]
pub(crate) fn ties_without(
    inbox: &BTreeMap<InboxId, InboxDoc>,
    gone: &[HostName],
    now: &Timestamp,
) -> Vec<(InboxId, InboxDoc)> {
    newest_setup_docs(inbox)
        .into_iter()
        .filter_map(|(repo, id)| {
            let (_, rows) = inbox.get(id)?.repo_setup()?;
            let tie = rows.machines.as_ref()?;
            let MachineTie::Order(names) = tie else {
                return None;
            };
            if !names.iter().any(|name| gone.contains(name)) {
                return None;
            }
            let dropped = gone
                .iter()
                .fold(tie.clone(), |tie, name| drop_machine(&tie, name));
            let rows = RepoSetup {
                machines: Some(dropped),
                ..rows.clone()
            };
            let id = InboxId::new(format!(
                "{}-repoSetup-tie-{}",
                now.epoch_millis(),
                repo.as_str().replacen('/', "--", 1)
            ))
            .ok()?;
            let doc = InboxDoc::RepoSetup {
                repo: repo.as_str().to_owned(),
                rows: Box::new(rows),
                via: None,
                at: now.clone(),
                done_at: Some(now.clone()),
                note: None,
            };
            Some((id, doc))
        })
        .collect()
}

/// Why a `repoSetup` doc is refused for its Tie (P5-C12, review M5): it writes an empty `Order`
/// that the newest taken doc of its repository does not hold. One that keeps the empty `Order`
/// a removed machine left is taken, so a save of the other rows still goes through.
#[must_use]
pub fn new_empty_tie(doc: &InboxDoc, inbox: &BTreeMap<InboxId, InboxDoc>) -> Option<SetupRefusal> {
    let (repo, rows) = doc.repo_setup()?;
    let empty = Some(MachineTie::Order(Vec::new()));
    let kept = newest_rows(inbox, &repo).is_some_and(|newest| newest.machines == empty);
    (rows.machines == empty && !kept).then_some(SetupRefusal::EmptyTie)
}

/// A repository's push right, read at connect (user-flow P5, D13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RepoAccess {
    /// The user may push: Jarvis can open a PR.
    Write,
    /// Read only: "Jarvis cannot open a PR here".
    Read,
}

/// GitHub's `viewerPermission` values that may push (C10).
const PUSH_PERMISSIONS: [&str; 3] = ["ADMIN", "MAINTAIN", "WRITE"];

/// Whether GitHub's `viewerPermission` `permission` may push (C10): `ADMIN`, `MAINTAIN` or
/// `WRITE`; `READ`, `TRIAGE` and none may not.
fn may_push(permission: Option<&str>) -> bool {
    permission.is_some_and(|permission| PUSH_PERMISSIONS.contains(&permission))
}

impl RepoAccess {
    /// The push right of GitHub's `viewerPermission` `permission` (C10, D13): [`Self::Write`]
    /// for `ADMIN`, `MAINTAIN` or `WRITE`, else [`Self::Read`]. A repository GitHub does not
    /// resolve for the token has no right to read: its `access` stays unknown (review I2).
    #[must_use]
    pub fn of(permission: Option<&str>) -> Self {
        if may_push(permission) {
            Self::Write
        } else {
            Self::Read
        }
    }
}

/// One repository of the viewer's on GitHub (C10's `viewer.repositories` node), as the code
/// host lists it, newest push first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedRepo {
    /// The repository.
    pub repo: RepoName,
    /// GitHub's `viewerPermission`; none: no permission.
    pub permission: Option<String>,
    /// It is private.
    pub private: bool,
    /// It is archived: no PR can open there.
    pub archived: bool,
}

/// One repository `github.repos` lists (user-flow P5, C10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RepoChoice {
    /// The repository, `owner/name`.
    pub repo: RepoName,
    /// The user may push to it.
    pub push: bool,
    /// It is private.
    pub private: bool,
}

/// The most repositories Pick from GitHub lists (C10: one page of the viewer's).
pub const CHOICES_LIMIT: usize = 100;

/// Pick from GitHub's list (C10) of the viewer's `listed` repositories, in their order (newest
/// push first): each archived one left out, and with a `query`, only those whose `owner/name`
/// holds it, ignoring case; at most [`CHOICES_LIMIT`]. A read-only repository stays, with
/// `push` false (the HUD says "read only: Jarvis cannot open a PR here").
#[must_use]
pub fn choices(listed: Vec<ListedRepo>, query: Option<&str>) -> Vec<RepoChoice> {
    let wanted = query.map(str::trim).unwrap_or_default().to_lowercase();
    listed
        .into_iter()
        .filter(|repo| !repo.archived)
        .filter(|repo| repo.repo.as_str().to_lowercase().contains(&wanted))
        .take(CHOICES_LIMIT)
        .map(|repo| RepoChoice {
            push: may_push(repo.permission.as_deref()),
            private: repo.private,
            repo: repo.repo,
        })
        .collect()
}

/// Why a remote device's `repoSetup` doc whose command rows differ from the newest taken doc's
/// is refused (Rulings R5, R16, R17; spec §5.7): what runs on the machine is decided at the
/// desktop.
pub const COMMANDS_AT_THE_DESKTOP: &str =
    "changing the commands Jarvis runs is done at the desktop";

/// The rows only the desktop changes: what Jarvis runs on the machine (install, checks, parts,
/// dev server, files to copy; Rulings R5, R16) and what the agents may run there (the
/// permission mode and the allow list; §10 rule 7, Rulings R2, R14). The Review step's
/// reviewers are a flow's now, which `flow::changes_what_runs` keeps at the desktop (D17). The
/// Tie (`machines`, user-flow P5) is where it runs.
const MACHINE_ROWS: [SetupRow; 12] = [
    SetupRow::Install,
    SetupRow::Checks,
    SetupRow::Parts,
    SetupRow::DevServer,
    // Issue #84: it names a file Jarvis reads and sends, and a step the Worker is asked to run.
    SetupRow::QaReady,
    // Issue #83: what a Worker's server runs with, and the port its QA serves on.
    SetupRow::ServerEnv,
    SetupRow::QaPort,
    // Issue #85: the commands a Worker runs to serve a production build.
    SetupRow::PreviewServer,
    SetupRow::FilesToCopy,
    SetupRow::PermissionMode,
    SetupRow::AllowList,
    SetupRow::Machines,
];

impl RepoSetup {
    /// Whether this layer's desktop-only rows ([`MACHINE_ROWS`]: the commands, the permission
    /// mode, the allow list) are `other`'s: each row set to the same value, or
    /// cleared in both, or left out of both.
    fn same_commands(&self, other: &Self) -> bool {
        MACHINE_ROWS
            .into_iter()
            .all(|row| !self.row_differs(other, row))
    }

    /// Whether desktop-only row `row` of this layer differs from `other`'s: its value, or
    /// whether it is cleared. Any other row reads the same (issue #10 names only these).
    fn row_differs(&self, other: &Self, row: SetupRow) -> bool {
        let value = match row {
            SetupRow::Install => self.install != other.install,
            SetupRow::Checks => self.checks != other.checks,
            SetupRow::Parts => self.parts != other.parts,
            SetupRow::DevServer => self.dev_server != other.dev_server,
            SetupRow::FilesToCopy => self.files_to_copy != other.files_to_copy,
            SetupRow::PermissionMode => self.permission_mode != other.permission_mode,
            SetupRow::AllowList => self.allow_list != other.allow_list,
            SetupRow::Machines => self.machines != other.machines,
            SetupRow::QaReady => self.qa_ready != other.qa_ready,
            SetupRow::ServerEnv => self.server_env != other.server_env,
            SetupRow::QaPort => self.qa_port != other.qa_port,
            SetupRow::PreviewServer => self.preview_server != other.preview_server,
            SetupRow::PrTemplate
            | SetupRow::PrTitlePattern
            | SetupRow::PrTextChecks
            | SetupRow::PrFooter
            | SetupRow::BranchPattern
            | SetupRow::Reviewers
            | SetupRow::Board => return false,
        };
        value || self.cleared.contains(&row) != other.cleared.contains(&row)
    }

    /// Why these rows break a rule: a cleared row whose value is never none, or one that is
    /// also set, a blank board word or field, an allow list entry that is no entry, a dev
    /// server's start timeout out of range, or a command with a long dash or a curly quote
    /// (issue #11); none when they keep them all.
    #[must_use]
    pub fn refusal(&self) -> Option<SetupRefusal> {
        let cleared = self.cleared.iter().find_map(|&row| {
            if !row.may_be_cleared() {
                Some(SetupRefusal::NotClearable(row))
            } else if self.sets(row) {
                Some(SetupRefusal::SetAndCleared(row))
            } else {
                None
            }
        });
        let blank = self
            .board
            .as_ref()
            .filter(|board| board.has_a_blank())
            .map(|_| SetupRefusal::BlankBoardWord);
        let entry = self.allow_list.iter().flatten().find_map(|entry| {
            if entry.read_without_source {
                return Some(SetupRefusal::AllowEntryWithoutSource(entry.text.clone()));
            }
            valid_entry(&entry.text, entry.match_)
                .err()
                .map(|why| SetupRefusal::AllowEntry {
                    text: entry.text.clone(),
                    why,
                })
        });
        let start_timeout = self
            .dev_server
            .iter()
            .map(|server| (None, server))
            .chain(self.parts.iter().flatten().filter_map(|part| {
                part.dev_server
                    .as_ref()
                    .map(|server| (Some(part.path.as_str()), server))
            }))
            .find_map(|(part, server)| server.refusal(part));
        cleared
            .or(blank)
            .or(entry)
            .or(start_timeout)
            .or_else(|| self.pr_text_refusal())
            .or_else(|| {
                self.branch_pattern
                    .as_deref()
                    .and_then(super::branch_name::pattern_refusal)
                    .map(SetupRefusal::BranchPattern)
            })
            .or_else(|| {
                self.qa_ready
                    .as_ref()
                    .and_then(QaReadyCheck::refusal)
                    .map(SetupRefusal::QaReady)
            })
            .or_else(|| self.qa_server_refusal())
            .or_else(|| self.command_refusal())
    }

    /// Why this layer's QA server rows break a rule (issue #83): an environment value that is
    /// none, or a fixed QA port below 1024 or that is the own port of a dev server of this
    /// layer. A dev server of another layer on that port makes the QA serve on the Worker's
    /// own port (`qa_port::fixed_port`).
    fn qa_server_refusal(&self) -> Option<SetupRefusal> {
        let env = self
            .server_env
            .as_deref()
            .and_then(env_refusal)
            .map(SetupRefusal::ServerEnv);
        let port = self.qa_port.and_then(|port| {
            let servers = self.dev_server.iter().chain(
                self.parts
                    .iter()
                    .flatten()
                    .filter_map(|part| part.dev_server.as_ref()),
            );
            port_refusal(port)
                .or_else(|| {
                    servers
                        .clone()
                        .any(|server| server.port == port)
                        .then(|| format!("{port} is a dev server's own port"))
                })
                .map(SetupRefusal::QaPort)
        });
        env.or(port)
    }

    /// Why this layer's PR text rows break a rule (issue #32): a title pattern that does not
    /// compile, a blank check name, or a footer line that is blank or more than one line
    /// (issue #130).
    fn pr_text_refusal(&self) -> Option<SetupRefusal> {
        let pattern = self.pr_title_pattern.as_deref().and_then(|pattern| {
            regex::Regex::new(pattern)
                .err()
                .map(|error| SetupRefusal::TitlePattern(error.to_string()))
        });
        let blank = self
            .pr_text_checks
            .iter()
            .flatten()
            .any(|check| check.trim().is_empty())
            .then_some(SetupRefusal::BlankTextCheck);
        let footer = self
            .pr_footer
            .as_deref()
            .filter(|line| line.trim().is_empty() || line.contains(['\n', '\r']))
            .map(|_| SetupRefusal::PrFooter);
        pattern.or(blank).or(footer)
    }

    /// The first command of this layer that holds a long dash or a curly quote (issue #11),
    /// named as the HUD names it.
    fn command_refusal(&self) -> Option<SetupRefusal> {
        let named = |what: String, command: &Command| {
            command
                .refusal()
                .map(|why| SetupRefusal::Command { what, why })
        };
        let checks = |what: &str, checks: &[Command]| {
            checks
                .iter()
                .enumerate()
                .find_map(|(at, check)| named(format!("{what} {}", at + 1), check))
        };
        let server = |what: &str, server: Option<&DevServer>| {
            server.and_then(|server| named(format!("{what}'s command"), &server.command))
        };
        self.install
            .as_ref()
            .and_then(|install| named("the install".to_owned(), install))
            .or_else(|| checks("check", self.checks.as_deref().unwrap_or_default()))
            .or_else(|| server("the dev server", self.dev_server.as_ref()))
            .or_else(|| {
                self.preview_server.as_ref().and_then(|preview| {
                    named("the production preview's build".to_owned(), &preview.build).or_else(
                        || named("the production preview's start".to_owned(), &preview.start),
                    )
                })
            })
            .or_else(|| {
                self.parts
                    .iter()
                    .flatten()
                    .enumerate()
                    .find_map(|(at, part)| {
                        let what = format!("part {}", at + 1);
                        checks(&format!("{what}'s check"), &part.checks)
                            .or_else(|| server(&what, part.dev_server.as_ref()))
                    })
            })
    }

    /// Whether this layer sets a value for `row`.
    fn sets(&self, row: SetupRow) -> bool {
        match row {
            SetupRow::Install => self.install.is_some(),
            SetupRow::Checks => self.checks.is_some(),
            SetupRow::Parts => self.parts.is_some(),
            SetupRow::DevServer => self.dev_server.is_some(),
            SetupRow::FilesToCopy => self.files_to_copy.is_some(),
            SetupRow::PrTemplate => self.pr_template.is_some(),
            SetupRow::PrTitlePattern => self.pr_title_pattern.is_some(),
            SetupRow::PrTextChecks => self.pr_text_checks.is_some(),
            SetupRow::PrFooter => self.pr_footer.is_some(),
            SetupRow::BranchPattern => self.branch_pattern.is_some(),
            SetupRow::QaReady => self.qa_ready.is_some(),
            SetupRow::ServerEnv => self.server_env.is_some(),
            SetupRow::QaPort => self.qa_port.is_some(),
            SetupRow::PreviewServer => self.preview_server.is_some(),
            SetupRow::Reviewers => self.reviewers.is_some(),
            SetupRow::Board => self.board.is_some(),
            SetupRow::PermissionMode => self.permission_mode.is_some(),
            SetupRow::AllowList => self.allow_list.is_some(),
            SetupRow::Machines => self.machines.is_some(),
        }
    }
}

/// The name of one row of a Setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SetupRow {
    Install,
    Checks,
    Parts,
    DevServer,
    FilesToCopy,
    PrTemplate,
    PrTitlePattern,
    PrTextChecks,
    PrFooter,
    BranchPattern,
    QaReady,
    ServerEnv,
    QaPort,
    PreviewServer,
    Reviewers,
    Board,
    PermissionMode,
    AllowList,
    Machines,
}

impl SetupRow {
    /// The row's name on the wire.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Checks => "checks",
            Self::Parts => "parts",
            Self::DevServer => "devServer",
            Self::FilesToCopy => "filesToCopy",
            Self::PrTemplate => "prTemplate",
            Self::PrTitlePattern => "prTitlePattern",
            Self::PrTextChecks => "prTextChecks",
            Self::PrFooter => "prFooter",
            Self::BranchPattern => "branchPattern",
            Self::QaReady => "qaReady",
            Self::ServerEnv => "serverEnv",
            Self::QaPort => "qaPort",
            Self::PreviewServer => "previewServer",
            Self::Reviewers => "reviewers",
            Self::Board => "board",
            Self::PermissionMode => "permissionMode",
            Self::AllowList => "allowList",
            Self::Machines => "machines",
        }
    }

    /// The row's label, as the Setup tab shows it (the HUD's `SETUP_LABELS`): the words of a
    /// remote change's notice (issue #10).
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Install => "Install",
            Self::Checks => "Checks",
            Self::Parts => "Parts",
            Self::DevServer => "Dev server",
            Self::FilesToCopy => "Files to copy",
            Self::PrTemplate => "PR template",
            Self::PrTitlePattern => "PR title pattern",
            Self::PrTextChecks => "Checks on PR text",
            Self::PrFooter => "PR footer",
            Self::BranchPattern => "Branch name pattern",
            Self::QaReady => "QA readiness check",
            Self::ServerEnv => "Server environment values",
            Self::QaPort => "QA needs a fixed port",
            Self::PreviewServer => "Production preview",
            Self::Reviewers => "Reviewers",
            Self::Board => "Board words",
            Self::PermissionMode => "Mode",
            Self::AllowList => "Allowed commands",
            Self::Machines => "Machines",
        }
    }

    /// Whether the row's value may be none, so a layer may clear it. A list row is none as an
    /// empty list, and `reviewers` as `none`: a layer sets that value instead.
    #[must_use]
    pub fn may_be_cleared(self) -> bool {
        matches!(
            self,
            Self::Install
                | Self::DevServer
                | Self::PrTemplate
                | Self::PrTitlePattern
                | Self::PrFooter
                | Self::BranchPattern
                | Self::QaReady
                | Self::QaPort
                | Self::PreviewServer
                | Self::Board
        )
    }
}

/// Where a row's value comes from, as the HUD shows it beside the row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub enum SetupSource {
    /// The built-in default (DEFAULT).
    Default,
    /// Read from a file of the repository (FOUND).
    Found {
        /// The file, relative to the repository's root.
        file: String,
    },
    /// Proposed by the setup call (PROPOSED).
    Proposed,
    /// My defaults, the layer for every repository (MY DEFAULT, user-flow P4).
    MyDefault,
    /// Set by the user in a `repoSetup` doc (SET HERE).
    SetHere,
}

/// A row's value and where it comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Shown<T> {
    /// The value.
    pub value: T,
    /// Where it comes from.
    pub source: SetupSource,
}

/// Where a repository's Setup stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SetupState {
    /// Nothing read yet.
    Unset,
    /// Its files are being read and the setup call runs.
    Reading,
    /// A proposal waits for the user's LOOKS RIGHT.
    Proposed,
    /// The user confirmed the proposal: the repository's Items may start.
    Confirmed,
}

/// What the detection and the setup call propose for a repository: the rows, each row's source
/// (a row with none listed reads `proposed`), and whether no tests were found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct SetupProposal {
    /// The proposed rows.
    pub setup: RepoSetup,
    /// Where each proposed row comes from.
    pub sources: BTreeMap<SetupRow, SetupSource>,
    /// No tests were found: the Checks row says "none found".
    pub no_tests: bool,
}

impl SetupProposal {
    /// The source of `row`: the one listed, else `proposed`.
    fn source(&self, row: SetupRow) -> SetupSource {
        self.sources
            .get(&row)
            .cloned()
            .unwrap_or(SetupSource::Proposed)
    }
}

/// A connected repository: where its Setup stands, the proposal, and when it was connected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct RepoEntry {
    /// Where its Setup stands.
    pub state: SetupState,
    /// The proposal; none before the detection ran.
    pub proposal: Option<SetupProposal>,
    /// When the repository was connected.
    pub connected_at: Timestamp,
    /// Why its last read failed; absent before one failed, and once a read is asked again. A
    /// Run start does not read a repository whose read failed (Ruling R12): a new Item of it or
    /// a new doc does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub failed: Option<String>,
    /// The user connected it with a `repoSetup` doc (user-flow P5, D12, P5-R14): that connect
    /// was the trust consent, its trust entry written then, so its setup card does not say the
    /// sentence again. Absent: its first Item connected it, and its trust waits for the first
    /// start.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub by_setup_doc: bool,
    /// Its push right, read at connect (user-flow P5, D13; `setup_card::access_read`); absent
    /// before the read landed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub access: Option<RepoAccess>,
}

/// A repository's Setup as the rules read it: each row's value and its source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct ResolvedSetup {
    pub install: Shown<Option<Command>>,
    pub checks: Shown<Vec<Command>>,
    pub parts: Shown<Vec<Part>>,
    pub dev_server: Shown<Option<DevServer>>,
    pub files_to_copy: Shown<Vec<String>>,
    pub pr_template: Shown<Option<String>>,
    pub pr_title_pattern: Shown<Option<String>>,
    pub pr_text_checks: Shown<Vec<String>>,
    pub pr_footer: Shown<Option<String>>,
    pub branch_pattern: Shown<Option<String>>,
    pub qa_ready: Shown<Option<QaReadyCheck>>,
    pub server_env: Shown<Vec<ServerEnvValue>>,
    pub qa_port: Shown<Option<u16>>,
    pub preview_server: Shown<Option<PreviewServer>>,
    pub reviewers: Shown<Reviewers>,
    pub board: Shown<Option<Board>>,
    pub permission_mode: Shown<PermissionMode>,
    pub allow_list: Shown<Vec<AllowEntry>>,
    pub machines: Shown<MachineTie>,
}

/// A default row.
fn default_row<T>(value: T) -> Shown<T> {
    Shown {
        value,
        source: SetupSource::Default,
    }
}

impl ResolvedSetup {
    /// The built-in defaults, as `fixtures/repo-setup.json` holds them (a test reads that
    /// file): no install, checks, parts, dev server or files to copy, the reviewers of
    /// `CODEOWNERS` (GitHub's to request; none without the file), no board
    /// (no card moves, as the default profile's `board: null`), Safe auto with an empty allow
    /// list.
    #[must_use]
    pub fn defaults() -> Self {
        Self {
            install: default_row(None),
            checks: default_row(Vec::new()),
            parts: default_row(Vec::new()),
            dev_server: default_row(None),
            files_to_copy: default_row(Vec::new()),
            pr_template: default_row(None),
            pr_title_pattern: default_row(None),
            pr_text_checks: default_row(Vec::new()),
            pr_footer: default_row(None),
            branch_pattern: default_row(None),
            qa_ready: default_row(None),
            server_env: default_row(Vec::new()),
            qa_port: default_row(None),
            preview_server: default_row(None),
            reviewers: default_row(Reviewers::Codeowners),
            board: default_row(None),
            permission_mode: default_row(PermissionMode::SafeAuto),
            allow_list: default_row(Vec::new()),
            machines: default_row(MachineTie::All),
        }
    }

    /// These rows with each row `layer` sets in their place, from `source` (the row's source
    /// by its name).
    #[must_use]
    fn with(mut self, layer: &RepoSetup, source: &impl Fn(SetupRow) -> SetupSource) -> Self {
        // Each row: the layer's value, when it sets one, in place of the row's. A row whose
        // value may be none (`optional`) is none when the layer clears it.
        macro_rules! over {
            ($field:ident, $row:ident) => {
                if let Some(value) = &layer.$field {
                    self.$field = Shown {
                        value: value.clone(),
                        source: source(SetupRow::$row),
                    };
                }
            };
            (optional $field:ident, $row:ident) => {
                if layer.cleared.contains(&SetupRow::$row) {
                    self.$field = Shown {
                        value: None,
                        source: source(SetupRow::$row),
                    };
                } else if let Some(value) = &layer.$field {
                    self.$field = Shown {
                        value: Some(value.clone()),
                        source: source(SetupRow::$row),
                    };
                }
            };
        }
        over!(optional install, Install);
        over!(checks, Checks);
        over!(parts, Parts);
        over!(optional dev_server, DevServer);
        over!(files_to_copy, FilesToCopy);
        over!(optional pr_template, PrTemplate);
        over!(optional pr_title_pattern, PrTitlePattern);
        over!(pr_text_checks, PrTextChecks);
        over!(optional pr_footer, PrFooter);
        over!(optional branch_pattern, BranchPattern);
        over!(optional qa_ready, QaReady);
        over!(server_env, ServerEnv);
        over!(optional qa_port, QaPort);
        over!(optional preview_server, PreviewServer);
        over!(reviewers, Reviewers);
        over!(optional board, Board);
        over!(permission_mode, PermissionMode);
        over!(allow_list, AllowList);
        over!(machines, Machines);
        self
    }
}

#[cfg(test)]
impl ResolvedSetup {
    /// These rows with `layer`'s in their place ([`ResolvedSetup::with`]), for another module's
    /// tests.
    pub(crate) fn with_for_tests(
        self,
        layer: &RepoSetup,
        source: &impl Fn(SetupRow) -> SetupSource,
    ) -> Self {
        self.with(layer, source)
    }
}

#[cfg(test)]
impl RepoSetup {
    /// The rows only the desktop changes ([`MACHINE_ROWS`]), for another module's tests.
    pub(crate) fn machine_rows_for_tests() -> &'static [SetupRow] {
        &MACHINE_ROWS
    }
}

impl ResolvedSetup {
    /// Whether the engine moves the repository's cards (the claim, On Hold, done): when the
    /// Setup has a board (Ruling R19). The built-in default has none, as the default profile
    /// moved no card (spec §10 rule 1: nothing gets worse).
    #[must_use]
    pub(crate) fn moves_cards(&self) -> bool {
        self.board.value.is_some()
    }

    /// The Status words the start step and the poll read a card's Status by, and its moves
    /// write: the board's; today's words without one.
    #[must_use]
    pub(crate) fn status_words(&self) -> StatusWords {
        self.board
            .value
            .as_ref()
            .map_or_else(StatusWords::default, |board| board.words.clone())
    }

    /// The project fields a rating reads of the board's card (Ruling R20); none without a board.
    #[must_use]
    pub(crate) fn board_fields(&self) -> &[String] {
        self.board
            .value
            .as_ref()
            .map_or(&[], |board| board.fields.as_slice())
    }

    /// These rows with the allow list as it is shown and granted (`allow_list::shown`): in Ask
    /// mode, while the list is not set here, the baseline first (D11). Every resolved Setup
    /// ends with it.
    #[must_use]
    fn with_baseline(mut self) -> Self {
        self.allow_list.value = shown(&self);
        self
    }
}

/// A Setup's dev servers (D19; a Part's since issue #7): the whole repository's and each Part's.
impl ResolvedSetup {
    /// Whether it runs a dev server: the whole repository's or a Part's. A start then takes a
    /// Worker port ([`ResolvedSetup::worker_ports`]).
    #[must_use]
    pub fn runs_a_dev_server(&self) -> bool {
        self.dev_server.value.is_some() || self.parts_with_a_server().next().is_some()
    }

    /// Every dev server: the whole repository's first, then each Part's in the Setup's order.
    #[must_use]
    pub fn dev_servers(&self) -> Vec<DevServerAt> {
        let root = self.dev_server.value.iter().map(|server| DevServerAt {
            part: None,
            server: server.clone(),
        });
        let parts = self
            .parts_with_a_server()
            .map(|(part, server)| DevServerAt {
                part: Some(part.path.clone()),
                server: server.clone(),
            });
        root.chain(parts).collect()
    }

    /// The folders of the Parts whose dev server the manual QA of a change uses: each Part
    /// with one that a `changed` path is in (`checks::in_part`, a nested Part and the Part
    /// around it both); a change not read (none), every Part with one, as the Checks run every
    /// Part's commands then (a change is never let through untested for a read that failed).
    #[must_use]
    pub fn qa_parts(&self, changed: Option<&[String]>) -> Vec<String> {
        self.parts_with_a_server()
            .filter(|(part, _)| {
                changed.is_none_or(|changed| {
                    changed
                        .iter()
                        .any(|path| super::checks::in_part(path, &part.path))
                })
            })
            .map(|(part, _)| part.path.clone())
            .collect()
    }

    /// The dev servers a QA of the Parts `parts` (their folders, [`ResolvedSetup::qa_parts`])
    /// uses: the whole repository's first, then each of those Parts' in the Setup's order. A
    /// folder of no Part with a dev server (the Setup changed since) names none.
    #[must_use]
    pub fn qa_servers(&self, parts: &[String]) -> Vec<DevServerAt> {
        self.dev_servers()
            .into_iter()
            .filter(|at| at.part.as_ref().is_none_or(|part| parts.contains(part)))
            .collect()
    }

    /// The ports a Worker's start may take, in the order it takes them: the whole repository's
    /// server's Worker ports, then each Part's (issue #7: which Part a Worker's change touches
    /// is not known at its start, so a start takes a port of any server's). Each port once, and
    /// never a server's own port nor the fixed QA port (issue #83). None without a dev server.
    #[must_use]
    pub fn worker_ports(&self) -> Vec<u16> {
        let servers = self.dev_servers();
        let own: Vec<u16> = servers
            .iter()
            .map(|at| at.server.port)
            .chain(self.qa_port.value)
            .collect();
        let mut ports: Vec<u16> = Vec::new();
        for port in servers.iter().flat_map(|at| at.server.worker_range()) {
            if !own.contains(&port) && !ports.contains(&port) {
                ports.push(port);
            }
        }
        ports
    }

    /// Each Part with a dev server, with it, in the Setup's order.
    fn parts_with_a_server(&self) -> impl Iterator<Item = (&Part, &DevServer)> {
        self.parts
            .value
            .iter()
            .filter_map(|part| Some((part, part.dev_server.as_ref()?)))
    }
}

/// The Copilot rule the rating applies (`rating::copilot_for`): `always` when the Review step
/// `review` lists the PR bot Copilot, else `never`. The old row's `opus-tier` is gone with it
/// (spec §6.2: a PR bot acts on every PR of a repository that has one).
#[must_use]
pub(crate) fn copilot_rule(review: &ReviewSetup) -> CopilotRule {
    if review.has_pr_bot(AiReviewer::Copilot) {
        CopilotRule::Always
    } else {
        CopilotRule::Never
    }
}

/// The `review` row a stored `copilot` row (schema 6 and before) reads as: the default Review
/// step with the PR bot Copilot added for `always` and `opus-tier`, none for `never` (the
/// layer sets no `review`). The store's schema 7 migration folds each stored layer with it.
#[must_use]
pub fn review_of_copilot(rule: CopilotRule) -> Option<ReviewSetup> {
    match rule {
        CopilotRule::Never => None,
        CopilotRule::Always | CopilotRule::OpusTier => {
            let mut review = ReviewSetup::default();
            review.reviewers.push(ReviewerSpec::PrBot {
                bot: AiReviewer::Copilot,
            });
            Some(review)
        }
    }
}

/// Rulings R16, R2, R14: why a remote device's `repoSetup` doc is refused against `inbox` now:
/// a desktop-only row ([`MACHINE_ROWS`]) that differs from the newest taken doc's of its repository
/// (a row that doc sets and this one leaves out counts), so a remote tab neither sets nor
/// resets what the desktop set; none for another doc. The actor judges a remote doc with it
/// before it is stored, so a refused doc never becomes the newest.
#[must_use]
pub fn resets_the_commands(
    doc: &InboxDoc,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Option<&'static str> {
    let (repo, rows) = doc.repo_setup()?;
    let newest = newest_rows(inbox, &repo).cloned().unwrap_or_default();
    if rows.machines != newest.machines {
        return Some(TIE_AT_THE_DESKTOP);
    }
    (!rows.same_commands(&newest)).then_some(COMMANDS_AT_THE_DESKTOP)
}

/// Issue #10: the desktop-only rows ([`MACHINE_ROWS`], in their order) whose value the
/// `repoSetup` doc `doc` changes against the newest taken doc of its repository in `inbox` (a
/// row that doc sets and this one leaves out counts, as in [`resets_the_commands`]); none for
/// a doc of another kind. What a paired device changed, when the desktop let it
/// (`remote_edit::judge`).
#[must_use]
pub fn machine_rows_changed(doc: &InboxDoc, inbox: &BTreeMap<InboxId, InboxDoc>) -> Vec<SetupRow> {
    let Some((repo, rows)) = doc.repo_setup() else {
        return Vec::new();
    };
    let newest = newest_rows(inbox, &repo).cloned().unwrap_or_default();
    MACHINE_ROWS
        .into_iter()
        .filter(|&row| rows.row_differs(&newest, row))
        .collect()
}

/// The rows `proposal` gives over the built-in defaults (each with its own source), with the
/// newest taken `repoSetup` doc of `repo` in `inbox` on top (`setHere`), and the allow list
/// with Ask mode's baseline: what the setup card shows before the user confirms it (Ruling
/// R18).
#[must_use]
pub(crate) fn proposed_under_the_doc(
    proposal: &SetupProposal,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
) -> ResolvedSetup {
    let mine = my_defaults_rows(inbox);
    let rows = over_my_defaults(&proposal.setup, mine.allow_list.as_ref());
    let setup = ResolvedSetup::defaults()
        .with(&mine, &|_| SetupSource::MyDefault)
        .with(&rows, &|row| proposal.source(row));
    match newest_rows(inbox, repo) {
        Some(rows) => setup.with(rows, &|_| SetupSource::SetHere),
        None => setup,
    }
    .with_baseline()
}

/// Whether `a` and `b` run the same commands on the machine: install, checks, parts, dev
/// server and files to copy (Ruling R18).
#[must_use]
pub(crate) fn same_commands(a: &ResolvedSetup, b: &ResolvedSetup) -> bool {
    a.install.value == b.install.value
        && a.checks.value == b.checks.value
        && a.parts.value == b.parts.value
        && a.dev_server.value == b.dev_server.value
        && a.files_to_copy.value == b.files_to_copy.value
}

/// Whether `path` (a `git status` entry, a folder's ending in `/`) is one of the Setup's
/// `files` to copy, or inside one of its folders: put in on purpose (a `.env`), never
/// committed (Ruling R31). The one rule of both the Checks step's commit check and the clean
/// up's "not pushed" (P1 Task 16). A folder git lists whole (`secrets/`) that only holds a
/// file to copy (`secrets/.env`) is not one: git does not say what else it holds.
#[must_use]
pub fn copied_in(path: &str, files: &[String]) -> bool {
    let path = path.trim_end_matches('/');
    files.iter().any(|file| {
        let file = file.trim_start_matches("./").trim_end_matches('/');
        !file.is_empty()
            && (path == file
                || path
                    .strip_prefix(file)
                    .is_some_and(|rest| rest.starts_with('/')))
    })
}

/// Whether `repo`'s Setup is confirmed: its Items may start.
#[must_use]
pub fn is_confirmed(state: &HudState, repo: &str) -> bool {
    entry_of(state, repo).is_some_and(|entry| entry.state == SetupState::Confirmed)
}

/// The Setup of `repo`: the built-in defaults, then its confirmed proposal (each row with its
/// own source, D2), then the newest taken `repoSetup` doc of `repo` in `inbox` (in the
/// engine's taking order, [`InboxDoc::taking_order`]), whose rows read `setHere`; the allow
/// list with Ask mode's baseline (`allow_list::shown`). The one seam every rule calls.
#[must_use]
pub fn setup_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &str,
) -> ResolvedSetup {
    layered(state, inbox, repo).with_baseline()
}

/// The allow list of `repo` as its newest layer stores it (Ruling R43): [`setup_of`]'s before
/// Ask mode's baseline, so no derived entry, no fold of an entry equal to a baseline one, and
/// each stored removal kept. What a doc that leaves the list unchanged writes back.
#[must_use]
pub fn stored_allow_list(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &str,
) -> Vec<AllowEntry> {
    layered(state, inbox, repo).allow_list.value
}

/// My defaults' layer of the Setup: the newest taken `myDefaults` doc's permission mode and
/// allow list (user-flow P4); empty without one.
fn my_defaults_rows(inbox: &BTreeMap<InboxId, InboxDoc>) -> RepoSetup {
    match super::flow::newest_my_defaults(inbox).map(|(_, doc)| doc) {
        Some(InboxDoc::MyDefaults {
            permission_mode,
            allow_list,
            ..
        }) => RepoSetup {
            permission_mode: *permission_mode,
            allow_list: allow_list.clone(),
            ..RepoSetup::default()
        },
        _ => RepoSetup::default(),
    }
}

/// `proposal`'s rows with its allow list started from My defaults' `mine` (D16): My defaults'
/// entries first, then each proposed entry My defaults does not hold. A proposal with no list
/// keeps none.
fn over_my_defaults(proposal: &RepoSetup, mine: Option<&Vec<AllowEntry>>) -> RepoSetup {
    let mut rows = proposal.clone();
    // D10: a proposal never ties a repository to machines; only a `repoSetup` doc does.
    rows.machines = None;
    if let (Some(list), Some(mine)) = (rows.allow_list.as_mut(), mine) {
        let proposed: Vec<AllowEntry> = list
            .drain(..)
            .filter(|entry| !mine.iter().any(|own| own.same_command(entry)))
            .collect();
        list.extend(mine.iter().cloned());
        list.extend(proposed);
    }
    rows
}

/// The rows of `repo` as its layers give them ([`setup_of`] before Ask mode's baseline): the
/// allow list as stored.
fn layered(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, repo: &str) -> ResolvedSetup {
    let mine = my_defaults_rows(inbox);
    let mut setup = ResolvedSetup::defaults().with(&mine, &|_| SetupSource::MyDefault);
    if let Some(proposal) = entry_of(state, repo)
        .filter(|entry| entry.state == SetupState::Confirmed)
        .and_then(|entry| entry.proposal.as_ref())
    {
        let rows = over_my_defaults(&proposal.setup, mine.allow_list.as_ref());
        setup = setup.with(&rows, &|row| proposal.source(row));
    }
    if let Some(rows) = RepoName::new(repo)
        .ok()
        .and_then(|repo| newest_rows(inbox, &repo))
    {
        setup = setup.with(rows, &|_| SetupSource::SetHere);
    }
    setup
}

/// The layer that adds the "Always allow" `entry` (user-flow P2 Task 6, D6) to `repo`'s allow
/// list: the newest taken `repoSetup` doc's rows (so every row set here stays), its allow list
/// the stored one (no derived baseline entry, Ruling R24) with `entry` in place of any entry
/// of the same command, last. None when the stored list grants that command already, set here
/// or proposed and ticked: nothing to add (an approval taken again after a restart adds it
/// once).
#[must_use]
pub(crate) fn with_always(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
    entry: &AllowEntry,
) -> Option<RepoSetup> {
    let stored = layered(state, inbox, repo.as_str()).allow_list.value;
    let granted = stored
        .iter()
        .any(|own| own.same_command(entry) && own.granted && own.source != AllowSource::Baseline);
    if granted {
        return None;
    }
    let mut rows = newest_rows(inbox, repo).cloned().unwrap_or_default();
    let mut list: Vec<AllowEntry> = stored
        .into_iter()
        .filter(|own| !own.same_command(entry))
        .collect();
    list.push(entry.clone());
    rows.allow_list = Some(list);
    rows.cleared.retain(|row| *row != SetupRow::AllowList);
    Some(rows)
}

/// The entry of `repo` in `state`; none for a repository not connected.
fn entry_of<'a>(state: &'a HudState, repo: &str) -> Option<&'a RepoEntry> {
    let repo = RepoName::new(repo).ok()?;
    state.repos.get(&repo)
}

/// The newest taken `repoSetup` doc of each repository in `inbox`, by the engine's taking
/// order: the doc whose rows [`setup_of`] reads, which the snapshot's slice keeps. A doc not
/// taken yet sets nothing.
#[must_use]
pub(crate) fn newest_setup_docs(
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> BTreeMap<RepoName, &InboxId> {
    newest_of_each_repository(
        inbox.iter().filter(|(_, doc)| doc.done_at().is_some()),
        |doc| doc.repo_setup().map(|(repo, _)| repo),
    )
}

/// The rows of the newest taken `repoSetup` doc of `repo`; none without one.
fn newest_rows<'a>(
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
) -> Option<&'a RepoSetup> {
    let id = *newest_setup_docs(inbox).get(repo)?;
    inbox.get(id)?.repo_setup().map(|(_, rows)| rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn command(text: &str) -> Command {
        Command::parse(text).unwrap()
    }

    fn server(port: u16, worker_ports: u16) -> DevServer {
        DevServer {
            command: command("npm run dev"),
            port,
            worker_ports,
            start_timeout_secs: START_TIMEOUT_DEFAULT_SECS,
        }
    }

    fn part(path: &str, dev_server: Option<DevServer>) -> Part {
        Part {
            path: path.to_owned(),
            checks: Vec::new(),
            dev_server,
        }
    }

    /// Issue #30: each Board word is the project's option of that name in any case, spacing or
    /// dash; one the project lacks keeps the default word; none found proposes no board.
    #[test]
    fn board_words_come_from_the_projects_status_options() {
        let options = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        };

        let board =
            board_from_options(&options(&["Backlog", "in-progress", "IN REVIEW", "Done"])).unwrap();

        assert_eq!(
            (
                board.words.in_progress.as_str(),
                board.words.in_review.as_str(),
                board.words.hold.as_str(),
                board.words.done.as_str()
            ),
            ("in-progress", "IN REVIEW", "On Hold", "Done")
        );
        assert_eq!(board.fields, Vec::<String>::new());
        assert_eq!(board_from_options(&options(&["Backlog", "Doing"])), None);
        assert_eq!(board_from_options(&[]), None);
    }

    /// Issue #9: a dev server stored or sent before the start timeout existed waits 30 s.
    #[test]
    fn a_dev_server_without_a_start_timeout_waits_30_s() {
        let old: DevServer = serde_json::from_value(
            json!({"command": "npm run dev", "port": 5173, "workerPorts": 5183}),
        )
        .unwrap();
        assert_eq!(old.start_timeout(), std::time::Duration::from_secs(30));
    }

    /// Issue #9: a slow server (a Maven build, then Quarkus) waits its own start timeout.
    #[test]
    fn a_dev_server_waits_its_own_start_timeout() {
        let slow: DevServer = serde_json::from_value(json!({"command": "mvn quarkus:dev",
            "port": 8280, "workerPorts": 8290, "startTimeoutSecs": 120}))
        .unwrap();
        assert_eq!(slow.start_timeout(), std::time::Duration::from_secs(120));
        assert_eq!(
            serde_json::to_value(&slow).unwrap()["startTimeoutSecs"],
            120
        );
    }

    /// Issue #9: a start timeout from 5 to 600 s is taken, the whole repository's and a Part's;
    /// any other is refused.
    #[test]
    fn a_start_timeout_outside_5_to_600_s_is_refused() {
        let rows = |secs: u16| {
            serde_json::from_value::<RepoSetup>(json!({"devServer": {"command": "npm run dev",
                "port": 5173, "workerPorts": 5183, "startTimeoutSecs": secs}}))
            .unwrap()
        };
        let part_rows = |secs: u16| {
            serde_json::from_value::<RepoSetup>(json!({"parts": [{"path": "apps/web",
                "checks": [], "devServer": {"command": "npm run dev", "port": 5173,
                "workerPorts": 5183, "startTimeoutSecs": secs}}]}))
            .unwrap()
        };
        for secs in [5, 120, 600] {
            assert_eq!(rows(secs).refusal(), None, "{secs}");
            assert_eq!(part_rows(secs).refusal(), None, "{secs}");
        }
        assert_eq!(
            rows(4).refusal(),
            Some(SetupRefusal::StartTimeout {
                part: None,
                secs: 4
            })
        );
        assert_eq!(
            rows(601).refusal().unwrap().to_string(),
            "the dev server's start timeout is 5 to 600 s, not 601"
        );
        assert_eq!(
            part_rows(0).refusal().unwrap().to_string(),
            "the dev server's start timeout is 5 to 600 s, not 0 (the part apps/web)"
        );
    }

    /// Issue #9: what a failed start printed last, on stdout and stderr alike, on one line: its
    /// last lines, each cut, colour codes and blank lines left out.
    #[test]
    fn the_last_output_is_the_last_lines_on_one_line() {
        let output = "[INFO] Scanning for projects...\n\
            \x1b[1;31m[ERROR]\x1b[m Failed to execute goal\r\n\n\
            [ERROR] one\n[ERROR] two\n[ERROR] three\n   \n[ERROR] four\n";
        assert_eq!(
            with_last_output("exited 1", output),
            "exited 1; last output: [ERROR] Failed to execute goal | [ERROR] one | \
             [ERROR] two | [ERROR] three | [ERROR] four"
        );
        let long = format!("{}\n", "x".repeat(500));
        let cut = with_last_output("exited 1", &long);
        assert_eq!(
            cut.chars().count(),
            "exited 1; last output: ".len() + LAST_OUTPUT_LINE_CHARS + 1,
            "{cut}"
        );
        assert!(cut.ends_with('…'), "{cut}");
    }

    /// Issue #9: no output, or only blank lines, adds nothing to the reason.
    #[test]
    fn a_start_with_no_output_keeps_its_reason() {
        assert_eq!(with_last_output("exited 1", ""), "exited 1");
        assert_eq!(with_last_output("exited 1", " \n\r\n"), "exited 1");
    }

    /// Issue #9: a line that holds a secret is left out whole, as a check's tail leaves it.
    #[test]
    fn a_line_with_a_secret_is_left_out_of_the_last_output() {
        let output = "token ghp_abcdefghijklmnopqrstuvwxyz0123\nport 8280 is taken\n";
        assert_eq!(
            with_last_output("exited 1", output),
            "exited 1; last output: port 8280 is taken"
        );
    }

    /// A Setup with no dev server for the whole repository and these Parts.
    fn with_parts(parts: Vec<Part>) -> ResolvedSetup {
        let mut setup = ResolvedSetup::defaults();
        setup.parts.value = parts;
        setup
    }

    /// Issue #7: a Part's dev server is a dev server of the repository.
    #[test]
    fn a_setup_whose_only_dev_server_is_a_parts_runs_a_dev_server() {
        let none = with_parts(vec![part("apps/web", None)]);
        let parts = with_parts(vec![
            part("apps/web", None),
            part("packages/ui", Some(server(6006, 6106))),
        ]);

        assert!(!none.runs_a_dev_server());
        assert!(parts.runs_a_dev_server());
        assert_eq!(
            parts.dev_servers(),
            vec![DevServerAt {
                part: Some("packages/ui".to_owned()),
                server: server(6006, 6106),
            }]
        );
    }

    /// Issue #7: the QA of a change uses the whole repository's server and the server of each
    /// Part the change touches; a change not read yet, every Part's.
    #[test]
    fn the_qa_uses_the_servers_of_the_parts_the_change_touches() {
        let mut setup = with_parts(vec![
            part("apps/web", Some(server(3000, 3100))),
            part("packages/ui", Some(server(6006, 6106))),
            part("packages/utils", None),
        ]);
        let changed = |paths: &[&str]| paths.iter().map(|path| (*path).to_owned()).collect();
        let web_and_utils: Vec<String> = changed(&["apps/web/a.ts", "packages/utils/b.ts"]);

        assert_eq!(setup.qa_parts(Some(&web_and_utils)), vec!["apps/web"]);
        assert_eq!(
            setup.qa_parts(Some(&changed(&["README.md"]))),
            Vec::<String>::new()
        );
        assert_eq!(setup.qa_parts(None), vec!["apps/web", "packages/ui"]);

        setup.dev_server.value = Some(server(4000, 4100));
        let servers = setup.qa_servers(&["packages/ui".to_owned(), "packages/utils".to_owned()]);
        assert_eq!(
            servers,
            vec![
                DevServerAt {
                    part: None,
                    server: server(4000, 4100),
                },
                DevServerAt {
                    part: Some("packages/ui".to_owned()),
                    server: server(6006, 6106),
                },
            ],
            "the whole repository's first; a Part with no server is none"
        );
    }

    /// Issue #7: a Worker's port comes from the whole repository's Worker ports first, then
    /// from each Part's in the Setup's order; each port once, and never a server's own port.
    #[test]
    fn the_worker_ports_are_the_repositorys_then_each_parts() {
        let mut setup = with_parts(vec![
            part("apps/web", Some(server(3000, 3010))),
            part("packages/ui", Some(server(3020, 3005))),
        ]);
        setup.dev_server.value = Some(server(4000, 4100));

        let ports = setup.worker_ports();

        let expected: Vec<u16> = (4100..4116)
            .chain(3010..3020)
            .chain(3021..3026)
            .chain(3005..3010)
            .collect();
        assert_eq!(ports, expected);
        assert_eq!(ResolvedSetup::defaults().worker_ports(), Vec::<u16>::new());
    }

    #[test]
    fn a_file_to_copy_or_a_path_in_its_folder_is_copied_in() {
        let files = [".env".to_owned(), "config/local/".to_owned()];
        assert!(copied_in(".env", &files));
        assert!(copied_in("config/local/a.json", &files));
        assert!(copied_in("config/local/", &files));
        assert!(!copied_in(".envrc", &files));
        assert!(!copied_in("config/localx", &files));
        // A folder git lists whole is not the file to copy inside it.
        assert!(!copied_in("secrets/", &["secrets/.env".to_owned()]));
    }

    fn state_with(entry: &Value) -> HudState {
        serde_json::from_value(json!({"run": null, "items": {}, "questions": {},
            "repos": {"acme/demo": entry}}))
        .unwrap()
    }

    /// `acme/demo` with a proposal: `npm ci` found in `package-lock.json`, `npm test` proposed,
    /// a dev server proposed, in `state`.
    fn proposed(state: &str) -> HudState {
        state_with(&json!({
            "state": state,
            "proposal": {
                "setup": {"install": "npm ci", "checks": ["npm test"],
                    "devServer": {"command": "npm run dev", "port": 5173, "workerPorts": 5180}},
                "sources": {"install": {"kind": "found", "file": "package-lock.json"}},
                "noTests": false
            },
            "connectedAt": "2026-11-18T09:00:00.000Z"
        }))
    }

    /// A taken `repoSetup` doc of `acme/demo` with `rows`, taken at `done_at`.
    fn doc(done_at: &str, rows: &Value) -> InboxDoc {
        serde_json::from_value(
            json!({"kind": "repoSetup", "repo": "acme/demo", "rows": rows,
            "at": "2026-11-18T09:00:00.000Z", "doneAt": done_at, "note": null}),
        )
        .unwrap()
    }

    fn inbox(docs: Vec<(&str, InboxDoc)>) -> BTreeMap<InboxId, InboxDoc> {
        docs.into_iter()
            .map(|(id, doc)| (InboxId::new(id).unwrap(), doc))
            .collect()
    }

    /// Ruling R43: the stored allow list is the newest layer's, as stored: in Ask mode the
    /// shown list folds an entry of the user's equal to a baseline one and drops a stored
    /// removal of a check no longer set; the stored list keeps both, so a doc written back from
    /// it narrows nothing.
    #[test]
    fn the_stored_allow_list_keeps_what_the_shown_one_folds() {
        let entries = json!([
            {"text": "npm test", "match": "exact", "granted": true, "source": "proposed"},
            {"text": "npm run old", "match": "exact", "granted": false, "source": "baseline"}
        ]);
        let docs = inbox(vec![(
            "1795000000000-repoSetup-a",
            doc(
                "2026-11-18T09:50:00.000Z",
                &json!({"permissionMode": "ask", "allowList": entries}),
            ),
        )]);
        let state = proposed("confirmed");

        let shown = setup_of(&state, &docs, "acme/demo").allow_list.value;
        let stored = stored_allow_list(&state, &docs, "acme/demo");

        assert!(
            !shown
                .iter()
                .any(|entry| entry.source == AllowSource::Proposed)
        );
        assert!(!shown.iter().any(|entry| entry.text == "npm run old"));
        assert_eq!(serde_json::to_value(&stored).unwrap(), entries);
    }

    /// Ruling R16: a remote doc without command rows, after a desktop doc that set the
    /// checks, would reset them: refused, and the checks stay.
    #[test]
    fn a_remote_doc_that_resets_the_desktops_checks_is_refused() {
        let desk = inbox(vec![(
            "1793534400000-repoSetup-a",
            doc("2026-11-18T09:01:00.000Z", &json!({"checks": ["npm test"]})),
        )]);
        let remote = doc(
            "2026-11-18T09:02:00.000Z",
            &json!({"instructions": "Small."}),
        );
        assert_eq!(
            resets_the_commands(&remote, &desk),
            Some(COMMANDS_AT_THE_DESKTOP)
        );
        let cleared = doc(
            "2026-11-18T09:02:00.000Z",
            &json!({"checks": ["npm test"],
            "cleared": ["install"]}),
        );
        assert_eq!(
            resets_the_commands(&cleared, &desk),
            Some(COMMANDS_AT_THE_DESKTOP),
            "a cleared command row differs too"
        );
        let state = proposed("confirmed");
        assert_eq!(
            setup_of(&state, &desk, "acme/demo").checks.value,
            vec![command("npm test")],
            "the checks stay"
        );
    }

    /// Ruling R16: the same command rows (none here, or the desktop's own) and another row
    /// changed: applied.
    #[test]
    fn a_remote_doc_with_the_same_command_rows_is_applied() {
        let desk = inbox(vec![(
            "1793534400000-repoSetup-a",
            doc("2026-11-18T09:01:00.000Z", &json!({"mergeAsk": false})),
        )]);
        let remote = doc(
            "2026-11-18T09:02:00.000Z",
            &json!({"instructions": "Small."}),
        );
        assert_eq!(resets_the_commands(&remote, &desk), None);
        let set = inbox(vec![(
            "1793534400000-repoSetup-a",
            doc(
                "2026-11-18T09:01:00.000Z",
                &json!({"checks": ["npm test"], "install": "npm ci"}),
            ),
        )]);
        let same = doc(
            "2026-11-18T09:02:00.000Z",
            &json!({"checks": ["npm test"],
            "install": "npm ci", "instructions": "Small."}),
        );
        assert_eq!(resets_the_commands(&same, &set), None);
        assert_eq!(
            resets_the_commands(&same, &BTreeMap::new()),
            Some(COMMANDS_AT_THE_DESKTOP)
        );
    }

    #[test]
    fn a_command_with_a_quote_or_a_shell_sign_is_refused() {
        for quoted in ["npm run \"dev\"", "sh -c 'npm test'"] {
            assert_eq!(Command::parse(quoted), Err(CommandError::Quote), "{quoted}");
        }
        for (text, sign) in [
            ("npm test; rm -rf x", ';'),
            ("npm test && npm run lint", '&'),
            ("npm test | tee log", '|'),
            ("npm test < input", '<'),
            ("npm test > log", '>'),
            ("echo `id`", '`'),
            ("echo $HOME", '$'),
            ("echo $(id)", '$'),
            ("make (all)", '('),
            ("make all)", ')'),
        ] {
            assert_eq!(
                Command::parse(text),
                Err(CommandError::ShellSign(sign)),
                "{text}"
            );
        }
        assert_eq!(
            Command::parse("npm test\nnpm run lint"),
            Err(CommandError::Newline)
        );
        assert_eq!(Command::parse("  \t "), Err(CommandError::Empty));
        assert_eq!(Command::parse(""), Err(CommandError::Empty));
        let refused = serde_json::from_value::<Command>(json!("npm test | tee log")).unwrap_err();
        assert!(refused.to_string().contains("shell sign"), "{refused}");
    }

    /// The HUD refuses the same texts before Apply (`ui/src/model/settings/setupRows.ts`): both read the list of
    /// `fixtures/setup-cases.json`, so the two rules cannot drift apart.
    #[test]
    fn the_shared_command_cases_hold() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../fixtures/setup-cases.json")).unwrap();
        let cases = &fixture["commands"];
        let refused = cases["refused"].as_array().unwrap();
        let accepted = cases["accepted"].as_array().unwrap();
        assert!(!refused.is_empty() && !accepted.is_empty());
        for case in refused {
            let text = case["text"].as_str().unwrap();
            let error = Command::parse(text).unwrap_err().to_string();
            assert_eq!(error, case["why"].as_str().unwrap(), "{text:?}");
        }
        for case in accepted {
            let text = case["text"].as_str().unwrap();
            assert_eq!(
                command(text).words().join(" "),
                case["command"].as_str().unwrap(),
                "{text:?}"
            );
        }
    }

    /// Issue #11: a Mac's smart dashes and quotes turn `--port` into `—port` and `'` into `’`;
    /// the program would get the mark, so a command that holds one is refused.
    #[test]
    fn a_long_dash_or_a_curly_quote_is_refused() {
        for text in ["pnpm dev \u{2014}port 3001", "pnpm dev \u{2013}-port 3001"] {
            assert_eq!(Command::parse(text), Err(CommandError::LongDash), "{text}");
        }
        for text in [
            "npm run \u{2018}dev",
            "npm run dev\u{2019}",
            "npm run \u{201C}dev",
            "npm run dev\u{201D}",
        ] {
            assert_eq!(
                Command::parse(text),
                Err(CommandError::CurlyQuote),
                "{text}"
            );
        }
        assert_eq!(
            CommandError::LongDash.to_string(),
            "a long dash: use two hyphens (--)"
        );
        assert_eq!(
            CommandError::CurlyQuote.to_string(),
            "a curly quote: use a straight one"
        );
        assert_eq!(
            command("pnpm dev --port 3001").words(),
            ["pnpm", "dev", "--port", "3001"]
        );
    }

    /// Issue #11: a command stored before the long dash was refused still reads, as it was
    /// stored (never changed by itself), so the store opens; it says why it needs a fix, and a
    /// new layer that holds it is refused, naming the row.
    #[test]
    fn a_stored_command_with_a_long_dash_reads_and_needs_a_fix() {
        let stored: Command = serde_json::from_value(json!("pnpm dev \u{2014}port 3001")).unwrap();
        assert_eq!(stored.to_string(), "pnpm dev \u{2014}port 3001");
        assert_eq!(stored.refusal(), Some(CommandError::LongDash));
        assert_eq!(command("pnpm dev --port 3001").refusal(), None);
        let still = serde_json::from_value::<Command>(json!("npm test | tee log")).unwrap_err();
        assert!(still.to_string().contains("shell sign"), "{still}");

        let rows = |value: Value| serde_json::from_value::<RepoSetup>(value).unwrap();
        let cases = [
            (
                json!({"install": "pnpm install \u{2014}frozen-lockfile"}),
                "the install: a long dash: use two hyphens (--)",
            ),
            (
                json!({"checks": ["pnpm test", "pnpm lint \u{2013}-fix"]}),
                "check 2: a long dash: use two hyphens (--)",
            ),
            (
                json!({"devServer": {"command": "pnpm dev \u{2014}port 3001", "port": 3001,
                    "workerPorts": 3011}}),
                "the dev server's command: a long dash: use two hyphens (--)",
            ),
            (
                json!({"parts": [{"path": "apps/web", "checks": [], "devServer": null},
                    {"path": "apps/api", "checks": ["npm run \u{201C}test\u{201D}"],
                        "devServer": null}]}),
                "part 2's check 1: a curly quote: use a straight one",
            ),
            (
                json!({"parts": [{"path": "apps/web", "checks": [], "devServer":
                    {"command": "pnpm dev \u{2014}port 3001", "port": 3001,
                        "workerPorts": 3011}}]}),
                "part 1's command: a long dash: use two hyphens (--)",
            ),
        ];
        for (layer, why) in cases {
            let refusal = rows(layer.clone()).refusal();
            assert_eq!(
                refusal.map(|refusal| refusal.to_string()).as_deref(),
                Some(why),
                "{layer}"
            );
            assert!(doc("2026-11-18T09:01:00.000Z", &layer).validate().is_err());
        }

        let layer = json!({"devServer": {"command": "pnpm dev \u{2014}port 3001",
            "port": 3001, "workerPorts": 3011}});
        let stored = inbox(vec![(
            "1793534400000-repoSetup-a",
            doc("2026-11-18T09:01:00.000Z", &layer),
        )]);
        let setup = setup_of(&proposed("confirmed"), &stored, "acme/demo");
        assert_eq!(
            setup
                .dev_server
                .value
                .map(|server| server.command.to_string()),
            Some("pnpm dev \u{2014}port 3001".to_owned()),
            "the stored doc still reads, unchanged"
        );
    }

    #[test]
    fn a_command_splits_on_spaces() {
        let command = command("  cargo   nextest run\t--workspace ");
        assert_eq!(command.words(), ["cargo", "nextest", "run", "--workspace"]);
        assert_eq!(command.to_string(), "cargo nextest run --workspace");
        assert_eq!(
            serde_json::to_value(&command).unwrap(),
            json!("cargo nextest run --workspace")
        );
        assert_eq!(
            serde_json::from_value::<Command>(json!("cargo nextest run --workspace")).unwrap(),
            command
        );
    }

    #[test]
    fn defaults_hold_with_no_proposal_and_no_doc() {
        let state = HudState::default();
        assert_eq!(
            setup_of(&state, &BTreeMap::new(), "acme/demo"),
            ResolvedSetup::defaults()
        );
        assert!(!is_confirmed(&state, "acme/demo"));
    }

    #[test]
    fn the_defaults_match_the_fixture() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../fixtures/repo-setup.json")).unwrap();
        let wire = serde_json::to_value(ResolvedSetup::defaults()).unwrap();
        let values: serde_json::Map<String, Value> = wire
            .as_object()
            .unwrap()
            .iter()
            .map(|(row, shown)| {
                assert_eq!(shown["source"], json!({"kind": "default"}), "{row}");
                (row.clone(), shown["value"].clone())
            })
            .collect();
        assert_eq!(Value::Object(values), fixture["defaults"]);
    }

    #[test]
    fn a_confirmed_proposal_keeps_found_and_proposed() {
        let state = proposed("confirmed");
        assert!(is_confirmed(&state, "acme/demo"));
        let setup = setup_of(&state, &BTreeMap::new(), "acme/demo");
        assert_eq!(
            setup.install,
            Shown {
                value: Some(command("npm ci")),
                source: SetupSource::Found {
                    file: "package-lock.json".to_owned()
                }
            }
        );
        assert_eq!(
            setup.checks,
            Shown {
                value: vec![command("npm test")],
                source: SetupSource::Proposed
            }
        );
        assert_eq!(setup.dev_server.source, SetupSource::Proposed);
        assert_eq!(
            setup
                .dev_server
                .value
                .map(|server| server.worker_range().len()),
            Some(16)
        );
        assert_eq!(setup.board, ResolvedSetup::defaults().board);
    }

    #[test]
    fn a_doc_row_wins_over_the_proposal_and_a_null_row_resets() {
        let state = proposed("confirmed");
        let older = doc(
            "2026-11-18T10:00:00.000Z",
            &json!({"checks": ["npm run test:unit"], "prTemplate": "PR.md"}),
        );
        let set = inbox(vec![("1-repoSetup-a", older.clone())]);
        let setup = setup_of(&state, &set, "acme/demo");
        assert_eq!(
            setup.checks,
            Shown {
                value: vec![command("npm run test:unit")],
                source: SetupSource::SetHere
            }
        );
        assert_eq!(
            setup.pr_template,
            Shown {
                value: Some("PR.md".to_owned()),
                source: SetupSource::SetHere
            }
        );

        // The newer doc is the whole layer: its null `checks` goes back to the proposal's.
        let newer = doc(
            "2026-11-18T11:00:00.000Z",
            &json!({"checks": null, "prTemplate": "PR.md"}),
        );
        let reset = inbox(vec![("1-repoSetup-a", older), ("2-repoSetup-b", newer)]);
        let setup = setup_of(&state, &reset, "acme/demo");
        assert_eq!(
            setup.checks,
            Shown {
                value: vec![command("npm test")],
                source: SetupSource::Proposed
            }
        );
        assert_eq!(setup.pr_template.source, SetupSource::SetHere);
        // Another repository's doc sets nothing here.
        assert_eq!(
            setup_of(&state, &reset, "acme/other"),
            ResolvedSetup::defaults()
        );
    }

    /// Ruling R6: a doc clears an optional row the proposal sets: none, set here. A row the
    /// doc leaves out still comes from the layer below.
    #[test]
    fn a_doc_may_clear_an_optional_row() {
        let state = proposed("confirmed");
        let cleared = doc(
            "2026-11-18T10:00:00.000Z",
            &json!({"cleared": ["install", "devServer"]}),
        );
        let setup = setup_of(
            &state,
            &inbox(vec![("1-repoSetup-a", cleared)]),
            "acme/demo",
        );
        assert_eq!(
            setup.install,
            Shown {
                value: None,
                source: SetupSource::SetHere
            }
        );
        assert_eq!(
            setup.dev_server,
            Shown {
                value: None,
                source: SetupSource::SetHere
            }
        );
        assert_eq!(setup.checks.source, SetupSource::Proposed);
    }

    /// Issue #32: the PR title pattern is a regular expression, and a check on the PR text has
    /// a name; a doc's rows over the defaults give both.
    #[test]
    fn the_pr_text_rows_take_a_pattern_and_check_names() {
        let rows = |value: Value| serde_json::from_value::<RepoSetup>(value).unwrap();
        let set =
            rows(json!({"prTitlePattern": "^(feat|fix): .+", "prTextChecks": ["pr-title-lint"]}));
        assert_eq!(set.refusal(), None);
        assert!(matches!(
            rows(json!({"prTitlePattern": "(feat"})).refusal(),
            Some(SetupRefusal::TitlePattern(_))
        ));
        assert_eq!(
            rows(json!({"prTextChecks": [" "]})).refusal(),
            Some(SetupRefusal::BlankTextCheck)
        );
        assert_eq!(rows(json!({"cleared": ["prTitlePattern"]})).refusal(), None);

        let setup = ResolvedSetup::defaults().with(&set, &|_| SetupSource::SetHere);

        assert_eq!(
            setup.pr_title_pattern.value.as_deref(),
            Some("^(feat|fix): .+")
        );
        assert_eq!(setup.pr_text_checks.value, ["pr-title-lint"]);
        // A layer that does not set them writes neither.
        assert_eq!(
            serde_json::to_value(RepoSetup::default())
                .unwrap()
                .get("prTitlePattern"),
            None
        );
    }

    /// Issue #130: the PR footer line is one line; a doc's row over the defaults gives it, a
    /// layer may clear it, and the default is none (the template's footer).
    #[test]
    fn the_pr_footer_row_takes_one_line() {
        let rows = |value: Value| serde_json::from_value::<RepoSetup>(value).unwrap();
        let set = rows(json!({"prFooter": "Signed by the team."}));
        assert_eq!(set.refusal(), None);
        assert_eq!(
            rows(json!({"prFooter": "  "})).refusal(),
            Some(SetupRefusal::PrFooter)
        );
        assert_eq!(
            rows(json!({"prFooter": "one\ntwo"})).refusal(),
            Some(SetupRefusal::PrFooter)
        );
        assert_eq!(rows(json!({"cleared": ["prFooter"]})).refusal(), None);
        assert_eq!(ResolvedSetup::defaults().pr_footer.value, None);

        let setup = ResolvedSetup::defaults().with(&set, &|_| SetupSource::SetHere);

        assert_eq!(
            setup.pr_footer.value.as_deref(),
            Some("Signed by the team.")
        );
        assert_eq!(setup.pr_footer.source, SetupSource::SetHere);
        assert_eq!(
            serde_json::to_value(RepoSetup::default())
                .unwrap()
                .get("prFooter"),
            None
        );
    }

    /// Issue #89: the branch name pattern names `{issue}` and only known placeholders; a
    /// doc's row over the defaults gives it, and the default is none.
    #[test]
    fn the_branch_pattern_row_takes_a_pattern_that_names_the_issue() {
        let rows = |value: Value| serde_json::from_value::<RepoSetup>(value).unwrap();
        let set = rows(json!({"branchPattern": "{type}/{issue}-{slug}"}));
        assert_eq!(set.refusal(), None);
        assert_eq!(
            rows(json!({"branchPattern": "{type}/{slug}"})).refusal(),
            Some(SetupRefusal::BranchPattern(
                "does not name {issue}".to_owned()
            ))
        );
        assert_eq!(rows(json!({"cleared": ["branchPattern"]})).refusal(), None);
        assert_eq!(ResolvedSetup::defaults().branch_pattern.value, None);

        let setup = ResolvedSetup::defaults().with(&set, &|_| SetupSource::SetHere);

        assert_eq!(
            setup.branch_pattern.value.as_deref(),
            Some("{type}/{issue}-{slug}")
        );
        assert_eq!(
            serde_json::to_value(RepoSetup::default())
                .unwrap()
                .get("branchPattern"),
            None
        );
    }

    /// Issue #84: the QA readiness check is a machine row, refused when its path or its
    /// session file is not one, layered like any row, and may be cleared.
    #[test]
    fn the_qa_readiness_row_is_a_machine_row_with_its_own_refusal() {
        let rows = |value: Value| serde_json::from_value::<RepoSetup>(value).unwrap();
        let set = rows(json!({"qaReady": {"path": "/api/me", "status": 200,
            "session": {"file": ".auth/admin.json"}}}));
        assert_eq!(set.refusal(), None);
        assert!(matches!(
            rows(json!({"qaReady": {"path": "/api/me", "status": 200,
                "session": {"file": "../admin.json"}}}))
            .refusal(),
            Some(SetupRefusal::QaReady(_))
        ));
        assert_eq!(rows(json!({"cleared": ["qaReady"]})).refusal(), None);
        assert!(MACHINE_ROWS.contains(&SetupRow::QaReady));
        assert_eq!(ResolvedSetup::defaults().qa_ready.value, None);

        let setup = ResolvedSetup::defaults().with(&set, &|_| SetupSource::SetHere);

        assert_eq!(
            setup.qa_ready.value.map(|check| check.path),
            Some("/api/me".to_owned())
        );
    }

    /// A layer clears only a row whose value may be none, and never one it also sets.
    #[test]
    fn a_layer_clears_only_an_optional_row_it_does_not_set() {
        let rows = |value: Value| serde_json::from_value::<RepoSetup>(value).unwrap();
        assert_eq!(
            rows(json!({"cleared": ["prTemplate", "board"]})).refusal(),
            None
        );
        assert_eq!(
            rows(json!({"cleared": ["checks"]})).refusal(),
            Some(SetupRefusal::NotClearable(SetupRow::Checks))
        );
        assert_eq!(
            rows(json!({"install": "npm ci", "cleared": ["install"]})).refusal(),
            Some(SetupRefusal::SetAndCleared(SetupRow::Install))
        );
        assert_eq!(
            SetupRefusal::NotClearable(SetupRow::PermissionMode).to_string(),
            "permissionMode cannot be cleared: set its value"
        );
        // A row clears as its wire name, which is not a value: "none" stays a command.
        assert_eq!(command("none").words(), ["none"]);
        assert!(
            serde_json::to_value(rows(json!({})))
                .unwrap()
                .get("cleared")
                .is_none()
        );
    }

    #[test]
    fn an_untaken_doc_sets_nothing_yet() {
        let mut untaken = doc("2026-11-18T10:00:00.000Z", &json!({"mergeAsk": false}));
        if let InboxDoc::RepoSetup { done_at, .. } = &mut untaken {
            *done_at = None;
        }
        let setup = setup_of(
            &HudState::default(),
            &inbox(vec![("1-repoSetup-a", untaken)]),
            "acme/demo",
        );
        assert_eq!(setup, ResolvedSetup::defaults());
    }

    #[test]
    fn an_unconfirmed_proposal_sets_nothing() {
        for state in ["unset", "reading", "proposed"] {
            let state = proposed(state);
            assert!(!is_confirmed(&state, "acme/demo"));
            assert_eq!(
                setup_of(&state, &BTreeMap::new(), "acme/demo"),
                ResolvedSetup::defaults()
            );
        }
    }

    /// Ruling R19: a board is a value. The built-in default has none (no card moves, as the
    /// default profile's `board: null`); a layer that sets the Board row moves cards, its
    /// default words too; a doc may clear it again.
    #[test]
    fn the_board_is_a_value_and_the_default_has_none() {
        use crate::domain::examples::setup_with;
        let words = json!({"done": "Done", "progress": "In Progress", "review": "In Review",
            "hold": "On Hold"});
        assert!(!ResolvedSetup::defaults().moves_cards());
        let board = setup_with(json!({"board": {"words": words, "fields": ["Size"]}}));
        assert!(board.moves_cards(), "the default words, set: a board");
        let state = proposed("confirmed");
        let cleared = inbox(vec![(
            "1793534400000-repoSetup-a",
            doc("2026-11-18T09:01:00.000Z", &json!({"cleared": ["board"]})),
        )]);
        assert!(!setup_of(&state, &cleared, "acme/demo").moves_cards());
    }

    /// A doc refuses a blank board word or field.
    #[test]
    fn a_blank_board_word_counts_for_nothing() {
        let blank: RepoSetup = serde_json::from_value(json!({"board": {"words":
            {"done": " ", "progress": "Doing", "review": "In Review", "hold": "Paused"}}}))
        .unwrap();
        assert!(blank.refusal().is_some(), "a blank board word");
        let field: RepoSetup = serde_json::from_value(json!({"board": {"words":
            {"done": "Done", "progress": "Doing", "review": "In Review", "hold": "Paused"},
            "fields": [""]}}))
        .unwrap();
        assert!(field.refusal().is_some(), "a blank project field");
    }

    #[test]
    fn the_permission_defaults_are_safe_auto_and_an_empty_list() {
        let defaults = ResolvedSetup::defaults();
        assert_eq!(defaults.permission_mode.value, PermissionMode::SafeAuto);
        assert_eq!(defaults.allow_list.value, Vec::new());
        assert_eq!(copilot_rule(&ReviewSetup::default()), CopilotRule::Never);
    }

    /// The Copilot row folds into the Review step: `always` and `opus-tier` read as the
    /// default reviewers and the PR bot Copilot, `never` as no `review` row.
    #[test]
    fn an_old_copilot_rule_folds_into_a_pr_bot() {
        let review = review_of_copilot(CopilotRule::OpusTier).unwrap();
        assert!(review.has_pr_bot(AiReviewer::Copilot));
        assert_eq!(review_of_copilot(CopilotRule::Always), Some(review));
        assert_eq!(review_of_copilot(CopilotRule::Never), None);
    }

    /// User-flow P4, D16: My defaults' permission mode and allow list are a layer under the
    /// confirmed proposal, and a proposal's allow list starts from My defaults' list, so it
    /// never hides it; a doc set here takes the list whole.
    #[test]
    fn a_proposal_starts_from_my_defaults_allow_list() {
        let mine = serde_json::from_value::<InboxDoc>(json!({"kind": "myDefaults",
            "permissionMode": "ask",
            "allowList": [{"text": "npm test", "match": "exact", "granted": true,
                "source": "setHere"}],
            "at": "2026-11-18T08:00:00.000Z", "doneAt": "2026-11-18T08:00:00.000Z",
            "note": null}))
        .unwrap();
        let docs = inbox(vec![("1795000000000-myDefaults-a", mine)]);
        let mut state = proposed("confirmed");
        let entry = state
            .repos
            .get_mut(&RepoName::new("acme/demo").unwrap())
            .unwrap();
        entry.proposal.as_mut().unwrap().setup.allow_list = Some(vec![AllowEntry::new(
            "npm run lint".to_owned(),
            AllowMatch::Exact,
            false,
            AllowSource::Proposed,
        )]);

        let stored = stored_allow_list(&state, &docs, "acme/demo");
        let texts: Vec<&str> = stored.iter().map(|entry| entry.text.as_str()).collect();
        assert_eq!(texts, ["npm test", "npm run lint"]);
        let setup = setup_of(&state, &docs, "acme/demo");
        assert_eq!(setup.permission_mode.value, PermissionMode::Ask);
        assert_eq!(setup.permission_mode.source, SetupSource::MyDefault);
        // A repository with no proposal reads My defaults' list as it is.
        let other = setup_of(&state, &docs, "acme/api");
        assert_eq!(other.allow_list.source, SetupSource::MyDefault);
    }

    /// Rulings R2, R14: the permission mode, the allow list and the Review step are the
    /// desktop's. A remote doc that sets any of them other than the newest taken doc does is
    /// refused; the same rows (the desktop's own) are applied.
    #[test]
    fn a_remote_doc_that_changes_the_permissions_is_refused() {
        let desk = inbox(vec![(
            "1793534400000-repoSetup-a",
            doc("2026-11-18T09:01:00.000Z", &json!({"prTemplate": "PR.md"})),
        )]);
        let rows = [
            ("permissionMode", json!("ask")),
            (
                "allowList",
                json!([{"text": "npm run lint", "match": "prefix", "granted": true}]),
            ),
        ];
        for (row, value) in rows {
            let remote = doc("2026-11-18T09:02:00.000Z", &json!({ row: value.clone() }));
            assert_eq!(
                resets_the_commands(&remote, &desk),
                Some(COMMANDS_AT_THE_DESKTOP),
                "a remote {row}"
            );
            let set = inbox(vec![(
                "1793534400000-repoSetup-a",
                doc("2026-11-18T09:01:00.000Z", &json!({ row: value.clone() })),
            )]);
            let same = doc(
                "2026-11-18T09:02:00.000Z",
                &json!({ row: value, "prTemplate": "PR.md" }),
            );
            assert_eq!(
                resets_the_commands(&same, &set),
                None,
                "the desktop's own {row}"
            );
            let reset = doc(
                "2026-11-18T09:02:00.000Z",
                &json!({"instructions": "Small."}),
            );
            assert_eq!(
                resets_the_commands(&reset, &set),
                Some(COMMANDS_AT_THE_DESKTOP),
                "a remote reset of {row}"
            );
        }
    }

    /// A desktop doc is never judged by the remote rule: it is taken, and its rows win.
    #[test]
    fn a_desktop_doc_sets_the_permissions_and_the_review() {
        let desk = inbox(vec![(
            "1793534400000-repoSetup-a",
            doc(
                "2026-11-18T09:01:00.000Z",
                &json!({"permissionMode": "ask", "allowList": []}),
            ),
        )]);
        let setup = setup_of(&proposed("confirmed"), &desk, "acme/demo");
        assert_eq!(setup.permission_mode.value, PermissionMode::Ask);
        assert_eq!(setup.permission_mode.source, SetupSource::SetHere);
        assert_eq!(
            setup.allow_list.value.len(),
            11,
            "an empty list set here still shows Ask's baseline"
        );
    }

    /// D11: in Ask mode the resolved list (what the snapshot shows) holds the baseline while
    /// the list is not set here: the git commands, then the install and the check, exact.
    #[test]
    fn ask_mode_shows_the_baseline_in_the_resolved_list() {
        let desk = inbox(vec![(
            "1793534400000-repoSetup-a",
            doc(
                "2026-11-18T09:01:00.000Z",
                &json!({"permissionMode": "ask"}),
            ),
        )]);
        let setup = setup_of(&proposed("confirmed"), &desk, "acme/demo");
        let texts: Vec<&str> = setup
            .allow_list
            .value
            .iter()
            .map(|entry| entry.text.as_str())
            .collect();
        assert_eq!(texts.len(), 11, "{texts:?}");
        assert_eq!(texts[..2], ["git status", "git diff"]);
        assert_eq!(texts[9..], ["npm ci", "npm test"]);
        assert!(
            setup
                .allow_list
                .value
                .iter()
                .all(|entry| entry.source == AllowSource::Baseline)
        );
    }

    /// A doc with an allow list entry `valid_entry` refuses is invalid: a `*` would be a
    /// wildcard in the agent's rules.
    #[test]
    fn a_doc_with_a_star_entry_is_refused() {
        let rows: RepoSetup = serde_json::from_value(json!({"allowList": [
            {"text": "rm -f build/*", "match": "exact", "granted": true, "source": "setHere"}]}))
        .unwrap();
        assert_eq!(
            rows.refusal(),
            Some(SetupRefusal::AllowEntry {
                text: "rm -f build/*".to_owned(),
                why: AllowError::Star
            })
        );
    }

    /// Ruling R10: a stored entry written before its source reads as `setHere` when granted,
    /// `proposed` when not; an entry writes its source back.
    #[test]
    fn an_entry_without_a_source_reads_by_its_tick() {
        let rows: RepoSetup = serde_json::from_value(json!({"allowList": [
            {"text": "npm run lint", "match": "prefix", "granted": true},
            {"text": "npm test", "match": "exact", "granted": false},
            {"text": "git add", "match": "prefix", "granted": true, "source": "baseline"}]}))
        .unwrap();
        let sources: Vec<AllowSource> = rows
            .allow_list
            .iter()
            .flatten()
            .map(|entry| entry.source)
            .collect();
        assert_eq!(
            sources,
            [
                AllowSource::SetHere,
                AllowSource::Proposed,
                AllowSource::Baseline
            ]
        );
    }

    /// Ruling R24: a new `repoSetup` doc names each entry's source (`invalid` without), while
    /// a doc stored before still reads: the store opens it with no check, and the rules read
    /// its entries by their tick.
    #[test]
    fn a_doc_entry_without_a_source_is_refused_and_an_old_stored_one_reads() {
        let rows_of = json!({"permissionMode": "ask", "allowList": [
            {"text": "npm run lint", "match": "prefix", "granted": true}]});
        let new = doc("2026-11-18T09:01:00.000Z", &rows_of);
        let (_, rows) = new.repo_setup().unwrap();
        assert_eq!(
            rows.refusal(),
            Some(SetupRefusal::AllowEntryWithoutSource(
                "npm run lint".to_owned()
            ))
        );
        assert!(
            new.validate().is_err(),
            "a new doc without a source is invalid"
        );
        let stored = inbox(vec![("1793534400000-repoSetup-a", new.clone())]);
        let setup = setup_of(&proposed("confirmed"), &stored, "acme/demo");
        assert!(
            crate::domain::allow_list::rules_of(&setup)
                .contains(&"Bash(npm run lint:*)".to_owned()),
            "the stored doc still reads"
        );
        // Its entry, written back, names its source: the next read is a full one.
        let written = serde_json::to_value(rows).unwrap();
        assert_eq!(written["allowList"][0]["source"], "setHere");
        let again: RepoSetup = serde_json::from_value(written).unwrap();
        assert_eq!(again.refusal(), None);
    }

    /// An allow list entry's match is `match` on the wire.
    #[test]
    fn an_allow_entry_reads_and_writes_back() {
        let wire = json!({"permissionMode": "ask",
            "allowList": [{"text": "npm run e2e:smoke", "match": "prefix", "granted": true,
                "source": "setHere"}]});
        let rows: RepoSetup = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(rows.permission_mode, Some(PermissionMode::Ask));
        assert_eq!(
            rows.allow_list.as_ref().map(|list| list[0].match_),
            Some(AllowMatch::Prefix)
        );
        let written = serde_json::to_value(&rows).unwrap();
        assert_eq!(written["allowList"], wire["allowList"]);
        assert_eq!(written["permissionMode"], wire["permissionMode"]);
    }

    /// D10 (Review Focus 4): a repository no doc ties runs on every machine, today's way.
    #[test]
    fn a_repository_with_no_machines_row_is_tied_to_all() {
        let state = proposed("confirmed");
        let setup = setup_of(&state, &BTreeMap::new(), "acme/demo");
        assert_eq!(setup.machines.value, MachineTie::All);
        assert_eq!(setup.machines.source, SetupSource::Default);
        assert_eq!(
            serde_json::to_value(&setup.machines.value).unwrap(),
            json!({"kind": "all"})
        );
        let order = MachineTie::Order(vec![HostName::new("Ubuntu").unwrap()]);
        assert_eq!(
            serde_json::to_value(&order).unwrap(),
            json!({"kind": "order", "machines": ["Ubuntu"]})
        );
        let tied = inbox(vec![(
            "1793534400000-repoSetup-a",
            doc(
                "2026-11-18T09:01:00.000Z",
                &json!({"machines": {"kind": "order", "machines": ["Ubuntu"]}}),
            ),
        )]);
        assert_eq!(setup_of(&state, &tied, "acme/demo").machines.value, order);
    }

    fn machine(name: &str, ticked: bool, up: bool) -> Machine {
        Machine {
            name: HostName::new(name).unwrap(),
            agents_at_once: 1,
            up,
            ticked,
            account: crate::domain::host::AccountFit::Same,
            low: None,
        }
    }

    fn names(names: &[&str]) -> Vec<HostName> {
        names
            .iter()
            .map(|name| HostName::new(*name).unwrap())
            .collect()
    }

    /// D10: `All` is every ticked machine that is up, in the list's order; an `Order` keeps its
    /// own order and only its listed, ticked machines that are up.
    #[test]
    fn tied_machines_reads_the_tie_in_its_order() {
        let machines = vec![
            machine("Desktop", true, true),
            machine("Laptop", true, true),
            machine("Ubuntu", false, true),
            machine("Mac", true, false),
        ];
        assert_eq!(
            tied_machines(&MachineTie::All, &machines),
            names(&["Desktop", "Laptop"])
        );
        let order = MachineTie::Order(names(&["Laptop", "Gone", "Desktop", "Ubuntu", "Mac"]));
        assert_eq!(
            tied_machines(&order, &machines),
            names(&["Laptop", "Desktop"])
        );
    }

    /// P5-R5: an `Order` of gone, unticked or down machines gives none, never `All`.
    #[test]
    fn an_order_of_gone_machines_gives_no_machine() {
        let machines = vec![machine("Desktop", true, true), machine("Mac", true, false)];
        let order = MachineTie::Order(names(&["Gone", "Mac"]));
        assert_eq!(tied_machines(&order, &machines), Vec::<HostName>::new());
    }

    /// D10: removing a machine drops it from an `Order`; `All` stays `All`.
    #[test]
    fn drop_machine_removes_the_name_from_an_order() {
        let gone = HostName::new("Ubuntu").unwrap();
        assert_eq!(drop_machine(&MachineTie::All, &gone), MachineTie::All);
        assert_eq!(
            drop_machine(&MachineTie::Order(names(&["Ubuntu", "Desktop"])), &gone),
            MachineTie::Order(names(&["Desktop"]))
        );
        assert_eq!(
            drop_machine(&MachineTie::Order(names(&["Ubuntu"])), &gone),
            MachineTie::Order(Vec::new()),
            "an order left empty holds its Items, it does not become All"
        );
    }

    /// D10, P5-R5: a `hosts.set` that removes a machine drops it from every Tie in the same
    /// commit: one taken doc per repository whose newest doc names it, its other rows kept.
    #[test]
    fn removing_a_machine_drops_it_from_every_tie() {
        let docs = inbox(vec![
            (
                "1793534400000-repoSetup-a",
                doc(
                    "2026-11-18T09:01:00.000Z",
                    &json!({"install": "npm ci",
                        "machines": {"kind": "order", "machines": ["Ubuntu", "Desktop"]}}),
                ),
            ),
            (
                "1793534400001-repoSetup-b",
                serde_json::from_value(json!({"kind": "repoSetup", "repo": "acme/api",
                    "rows": {"machines": {"kind": "all"}},
                    "at": "2026-11-18T09:00:00.000Z", "doneAt": "2026-11-18T09:01:00.000Z",
                    "note": null}))
                .unwrap(),
            ),
        ]);
        let now = Timestamp::new("2026-11-28T10:00:00.000Z").unwrap();
        let written = ties_without(&docs, &names(&["Ubuntu"]), &now);
        assert_eq!(written.len(), 1, "{written:?}");
        let (id, doc) = &written[0];
        assert_eq!(
            id.as_str(),
            format!("{}-repoSetup-tie-acme--demo", now.epoch_millis())
        );
        let (repo, rows) = doc.repo_setup().unwrap();
        assert_eq!(repo.as_str(), "acme/demo");
        assert_eq!(rows.machines, Some(MachineTie::Order(names(&["Desktop"]))));
        assert_eq!(rows.install, Some(command("npm ci")));
        assert_eq!(doc.done_at(), Some(&now));
        let mut after = docs.clone();
        after.extend(written);
        let state = HudState::default();
        assert_eq!(
            setup_of(&state, &after, "acme/demo").machines.value,
            MachineTie::Order(names(&["Desktop"]))
        );
        assert_eq!(ties_without(&after, &names(&["Mac"]), &now), Vec::new());
    }

    /// P5-C12, review M5: a doc that writes a new empty `Order` is refused; one that keeps the
    /// empty `Order` a removed machine left (a save of the other rows) is taken.
    #[test]
    fn only_a_new_empty_order_is_refused() {
        let empty = doc(
            "2026-11-18T09:01:00.000Z",
            &json!({"machines": {"kind": "order", "machines": []}}),
        );
        assert_eq!(
            new_empty_tie(&empty, &BTreeMap::new()),
            Some(SetupRefusal::EmptyTie)
        );
        let left = inbox(vec![("1793534400000-repoSetup-a", empty.clone())]);
        let save = doc(
            "2026-11-18T09:02:00.000Z",
            &json!({"install": "npm ci", "machines": {"kind": "order", "machines": []}}),
        );
        assert_eq!(
            new_empty_tie(&save, &left),
            None,
            "it keeps the empty order"
        );
        let all = doc(
            "2026-11-18T09:02:00.000Z",
            &json!({"machines": {"kind": "all"}}),
        );
        assert_eq!(new_empty_tie(&all, &BTreeMap::new()), None);
        let rows: RepoSetup =
            serde_json::from_value(json!({"machines": {"kind": "order", "machines": []}})).unwrap();
        assert_eq!(rows.refusal(), None, "the doc alone does not decide it");
    }

    /// P5-C12: an `Order` with no machines is refused; it never means `All`.
    #[test]
    fn an_order_with_no_machines_is_refused() {
        assert_eq!(
            SetupRefusal::EmptyTie.to_string(),
            "Pick at least one machine, or All"
        );
        // Final review Minor 7: the HUD reads the same words from the shared lines.
        let lines: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/hud-lines.json")).unwrap();
        assert_eq!(lines["emptyOrder"], SetupRefusal::EmptyTie.to_string());
        assert_eq!(lines["tieAtTheDesktop"], TIE_AT_THE_DESKTOP);
        let all: RepoSetup = serde_json::from_value(json!({"machines": {"kind": "all"}})).unwrap();
        assert_eq!(all.refusal(), None);
    }

    /// D10: a Tie is read from a `repoSetup` doc only: a proposal that names machines, a My
    /// defaults doc (that parses) with a `machines` key, and a flow file with one tie nothing.
    #[test]
    fn a_tie_is_never_read_from_a_flow_file_or_my_defaults() {
        let mut state = HudState::default();
        let mut proposal = SetupProposal::default();
        proposal.setup.machines = Some(MachineTie::Order(names(&["Ubuntu"])));
        state.repos.insert(
            RepoName::new("acme/demo").unwrap(),
            RepoEntry {
                state: SetupState::Confirmed,
                proposal: Some(proposal),
                connected_at: Timestamp::new("2026-11-18T09:00:00.000Z").unwrap(),
                failed: None,
                by_setup_doc: false,
                access: None,
            },
        );
        let mut mine: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/inbox-my-defaults.json"
        ))
        .unwrap();
        mine["machines"] = json!({"kind": "order", "machines": ["Ubuntu"]});
        mine["doneAt"] = json!("2026-11-18T09:01:00.000Z");
        let mine: InboxDoc = serde_json::from_value(mine).expect("a My defaults doc that parses");
        let docs = inbox(vec![("1793534400000-myDefaults-a", mine)]);
        assert_eq!(
            setup_of(&state, &docs, "acme/demo").machines.value,
            MachineTie::All
        );
        let file =
            r#"{"jarvis": 1, "machines": {"kind": "order", "machines": ["Ubuntu"]}, "flows": {}}"#;
        let read = crate::domain::flow_file::parse(file);
        assert!(
            read.as_ref()
                .is_ok_and(|content| !format!("{content:?}").contains("Ubuntu"))
                || read.is_err(),
            "a flow file carries no Tie: {read:?}"
        );
    }

    /// D10, Global Constraints: a Tie is the desktop's; a remote doc that changes it is
    /// refused, and one that repeats it is not.
    #[test]
    fn a_tie_change_from_a_remote_device_is_refused() {
        let desk = inbox(vec![(
            "1793534400000-repoSetup-a",
            doc(
                "2026-11-18T09:01:00.000Z",
                &json!({"machines": {"kind": "order", "machines": ["Ubuntu"]}}),
            ),
        )]);
        let changed = doc(
            "2026-11-18T09:02:00.000Z",
            &json!({"machines": {"kind": "all"}}),
        );
        assert_eq!(
            resets_the_commands(&changed, &desk),
            Some(TIE_AT_THE_DESKTOP)
        );
        let first = doc(
            "2026-11-18T09:02:00.000Z",
            &json!({"machines": {"kind": "order", "machines": ["Ubuntu"]}}),
        );
        assert_eq!(
            resets_the_commands(&first, &BTreeMap::new()),
            Some(TIE_AT_THE_DESKTOP),
            "a first tie too"
        );
        assert_eq!(resets_the_commands(&first, &desk), None, "the same tie");
    }
}
