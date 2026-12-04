//! The helper protocol: the frames between the controller and a host's helper
//! (`jarvis-engine host`), one JSON object per line, `{type, id, …}`.
//!
//! `id` is the controller's call id; every reply to a request carries it. An `exec` answers
//! with `out` frames and then one `exit`; a `serve` with one `started` and then one `exit`; a
//! `command` with one `exit` alone, which carries its output's tail; a `cancel` has no reply of
//! its own, the call's `exit` is its answer. Since helper 7 (user-flow P5) an `install` answers
//! with `out` frames and one `exit`, a `login` with zero or more `prompt` frames and one `exit`
//! (an `input` writes the user's code to its stdin and has no reply of its own: a refused
//! `input` is answered `error` with no id, which ends no call, so the sign-in it named goes on
//! and its later frames are still read), and a `clone`
//! with one `exit` that carries the clone's `path`. Each runs an engine-owned recipe
//! (`helper::install`, `helper::login`, `helper::clone`): the controller names only the tool,
//! or the repository's owner and name, never an argv or an address. Since helper 10 (bounded
//! resources) `room`, `stages`, `sizes` and `procs` each answer one reply of their own name, and
//! `unstage` a `purged`. The helper protocol is versioned on its own ([`HELPER_PROTOCOL`]),
//! apart from the HUD's.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::domain::Timestamp;
use crate::domain::room::Room;
use crate::domain::tools::{SignInCode, Tool};
use crate::helper::clones::CloneScan;
use crate::helper::probe::ToolOverrides;

/// The helper protocol version a `hello` names. 2: the probe reply carries the `PATH`
/// folders the helper searched, `cancel` also ends a pending probe, auth, clones or token
/// request, and a call the helper's exit stopped is answered `exiting`. 3 (D14, Plan 2A):
/// the `transcript`, `trust`, `read`, `ports`, `stage` and `serve` frames, `exec`'s
/// `detached` and the probe reply's `config`; every shape is fixed here (Ruling 2A-P1: the
/// `transcript` handler landed in Plan 2A's Task 12, `serve`'s in Task 15). 4 (remote hosts,
/// spec §4.6): the probe reply's `now`. 5 (user flow P1, Task 7): the `command` frame, a
/// repository's command run in a worktree on the user's interactive `PATH`, and `exit`'s `tail`;
/// and (Task 16b, the same release) the `purge` frame, a session's transcript deleted. 6 (user
/// flow P2, Task 4): a `command`'s `stdin` and `output` (`whole`: `exit`'s `stdout` and
/// `truncated`), the probe reply's `reviewers`, and a `read` of a job's `state.json`. 7 (user
/// flow P5, Task 1): the `install`, `login`, `input` and `clone` frames, the `prompt` reply,
/// `exit`'s `path`, the probe reply's `apiKey` and the auth reply's `claude.account`. 8 (issue
/// #24): the probe looks on the interactive shell's `PATH`, and its reply's `pathFrom` and
/// `startedWithoutShellPath`. 9 (issue #96): the `transcript` frame's `since`, and its reply's
/// `tokens`, `since` and `countedTo`. 10 (bounded resources, Task 6): the `room`, `stages`,
/// `unstage`, `sizes` and `procs` frames, what a machine has free and what Jarvis's folders and
/// processes take.
pub const HELPER_PROTOCOL: u32 = 10;

/// What leads the warning of a helper whose login shell failed. The log's own time, level and
/// target come before it on the line. It is the helper's note on its stderr, no reason its link
/// went, so the controller's `last_reason` passes over it.
pub(crate) const LOGIN_ENV_WARNING: &str = "login shell: keeping the plain environment";

/// The longest line either side reads: 32 MiB, as `serve`'s.
pub const MAX_LINE_BYTES: usize = 32 * 1024 * 1024;

/// One request line from the controller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum HelperRequest {
    /// The version lock; the helper answers with its own protocol whatever this one is.
    Hello {
        /// The controller's call id.
        id: String,
        /// The helper protocol the controller speaks.
        protocol: u32,
    },
    /// Where `claude`, `gh` and `git` are, and their versions. `exec` runs what the last
    /// probe found.
    Probe {
        /// The controller's call id.
        id: String,
        /// The host's path settings, which win over `PATH`.
        overrides: ToolOverrides,
    },
    /// Whether `claude` and `gh` are logged in.
    Auth {
        /// The controller's call id.
        id: String,
    },
    /// The clones under `roots`. `exec` runs only in a clone of the last reply.
    Clones {
        /// The controller's call id.
        id: String,
        /// The host's clone folders.
        roots: Vec<PathBuf>,
    },
    /// Runs one call.
    Exec {
        /// The controller's call id, which its `out` and `exit` frames carry.
        id: String,
        /// The call.
        #[serde(flatten)]
        exec: Exec,
    },
    /// Kills a running call and its process group; the call's `exit` follows. For a pending
    /// probe, auth, clones or token request, its tool runs' groups are killed and an `error`
    /// with code `cancelled` answers it; its result, if it still comes, changes nothing.
    Cancel {
        /// The call's id.
        id: String,
    },
    /// `gh auth token`, for the controller's GitHub client.
    Token {
        /// The controller's call id.
        id: String,
    },
    /// The tail of a session's transcript, read and parsed on the host.
    Transcript {
        /// The controller's call id.
        id: String,
        /// The session's id, `^[A-Za-z0-9_-]+$`.
        session_id: String,
        /// The session's folder, which names its transcript folder.
        cwd: PathBuf,
        /// The tail's tokens count the messages written after this time only (issue #96);
        /// none: every message.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since: Option<String>,
    },
    /// Deletes a session's transcript (spec §5.6, fact F13): only
    /// `<config>/projects/<slug of cwd>/<sessionId>.jsonl` and the session's own folder beside
    /// it, then the slug folder when that left it empty. Answered `purged`.
    Purge {
        /// The controller's call id.
        id: String,
        /// The session's id, `^[A-Za-z0-9_-]+$`.
        session_id: String,
        /// The session's folder (absolute), which names its transcript folder.
        cwd: PathBuf,
    },
    /// Reads, or with `set` writes, a clone's trust key in the host's `.claude.json`.
    Trust {
        /// The controller's call id.
        id: String,
        /// A clone of the last `clones` reply.
        path: PathBuf,
        /// Write the key (`true`), or only read it.
        set: bool,
    },
    /// One small file under a clone of the last scan, `<config>/skills` or
    /// `<config>/plugins`. A `*` component, allowed under `<config>/plugins` only, stands for
    /// each entry of its folder, in name order.
    Read {
        /// The controller's call id.
        id: String,
        /// The absolute path, with no `..`.
        path: PathBuf,
        /// The largest file read, at most 256 KiB.
        max_bytes: u64,
    },
    /// Which ports accept a TCP connect on `127.0.0.1`.
    Ports {
        /// The controller's call id.
        id: String,
        /// The ports to try.
        ports: Vec<u16>,
    },
    /// Writes attachment bytes under `<state dir>/attachments/<folder>/`.
    Stage {
        /// The controller's call id.
        id: String,
        /// The folder's name, `^[A-Za-z0-9._-]+$`, not `.` or `..`.
        folder: String,
        /// The files, written in order.
        files: Vec<StagedFile>,
    },
    /// The free disk under each folder and the machine's free memory. Answered `room`.
    Room {
        /// The controller's call id.
        id: String,
        /// The folders whose disks are read (the clone folders).
        folders: Vec<PathBuf>,
    },
    /// Each folder under `<state dir>/attachments/`, with its size and last change. Answered
    /// `stages`.
    Stages {
        /// The controller's call id.
        id: String,
    },
    /// Deletes `<state dir>/attachments/<folder>` and all in it. Refused for a name `stage`
    /// refuses and for a link; a folder that is not there is no error. Answered `purged`, with
    /// the folder when it was there.
    Unstage {
        /// The controller's call id.
        id: String,
        /// The folder's name, `^[A-Za-z0-9._-]+$`, not `.` or `..`.
        folder: String,
    },
    /// The bytes of the files under each path, links never followed. Refused unless every path
    /// is absolute, has no `..` and is in a clone of the last scan. Answered `sizes`.
    Sizes {
        /// The controller's call id.
        id: String,
        /// The files or folders to measure.
        paths: Vec<PathBuf>,
    },
    /// The processes whose working folder is one of `roots` or inside one. Answered `procs`.
    Procs {
        /// The controller's call id.
        id: String,
        /// The folders (Jarvis's worktrees).
        roots: Vec<PathBuf>,
    },
    /// Starts a dev server (D19): any program, in a clone of the last scan, no shell. It is
    /// answered `started` once it runs and `exit` when it ends; its output is not streamed.
    Serve {
        /// The controller's call id, which its `started` and `exit` frames carry.
        id: String,
        /// The program and its arguments.
        argv: Vec<String>,
        /// A clone of the last `clones` reply, or a folder inside one.
        cwd: PathBuf,
    },
    /// Installs `tool` with its official installer (user-flow P5, D8, P5-R15): the helper's own
    /// recipe, stdin closed. Answered with `out` frames, then one `exit` with its tail.
    Install {
        /// The controller's call id, which its `out` and `exit` frames carry.
        id: String,
        /// The tool.
        tool: Tool,
        /// The fakes' download base, in place of the official one; a release helper refuses
        /// it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<String>,
    },
    /// Signs `tool` in with its own sign-in (D7): the helper's own recipe. Answered with its
    /// output as `out` frames (whole lines, each with a secret dropped, no terminal escapes),
    /// zero or more `prompt` frames (the URL and the one-time code it read from the output),
    /// then one `exit`.
    Login {
        /// The controller's call id, which its `prompt` and `exit` frames carry.
        id: String,
        /// The tool.
        tool: Tool,
    },
    /// The user's code for a running `login` that reads one, written to its stdin. No reply of
    /// its own. Refused when no running call of its id reads stdin, with an `error` whose `id`
    /// is none: the refusal ends no call (only a frame with a call's id may end that call).
    Input {
        /// The running call's id.
        id: String,
        /// The code, as pasted; never in a `{:?}`.
        text: SignInCode,
    },
    /// Clones `https://github.com/<owner>/<name>.git` into `<root>/<name>` (D11, P5-R15): the
    /// helper builds the address from the owner and the name it checks, and runs the
    /// publish's hardening with the GitHub CLI's credentials on the command only. Refused
    /// unless `owner` and `name` are GitHub names, `root` is absolute under the helper's home
    /// and `<root>/<name>` does not exist. Answered with one `exit` with its tail and `path`.
    Clone {
        /// The controller's call id, which its `exit` frame carries.
        id: String,
        /// The repository's owner.
        owner: String,
        /// The repository's name.
        name: String,
        /// The clone folder the clone goes into.
        root: PathBuf,
    },
    /// Runs one repository command (a check, an install): any program, no shell, in a clone of
    /// the last scan or a folder inside one (a worktree). It is answered by one `exit` with the
    /// tail of its output; its output is not streamed.
    Command {
        /// The controller's call id, which its `exit` frame carries.
        id: String,
        /// The command.
        #[serde(flatten)]
        command: CommandCall,
    },
}

/// One repository command: what a `command` carries besides its id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CommandCall {
    /// The program and its arguments. A bare first word is looked up on the helper's command
    /// `PATH` (the user's interactive shell's, `helper::command`); a path is the worktree's.
    pub argv: Vec<String>,
    /// A clone of the last `clones` reply, or a folder inside one.
    pub cwd: PathBuf,
    /// How long the command may run before its process group is killed.
    pub timeout_ms: u64,
    /// Variables to set over the helper's environment, applied after `env_remove`, as an
    /// `exec`'s (Ruling R23: a check runs under the agent's push lock and `gh` sign-out).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// Variables to unset.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env_remove: Vec<String>,
    /// The text written to its stdin, as it is (not base64, unlike an `exec`'s), after which the
    /// pipe is closed; without it stdin is empty. A command reviewer's prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdin: Option<String>,
    /// What of its output the `exit` frame carries.
    #[serde(default, skip_serializing_if = "OutputKeep::is_tail")]
    pub output: OutputKeep,
}

/// What of a `command`'s output its `exit` frame carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum OutputKeep {
    /// The last 16 KiB of stdout and stderr, interleaved as read, as `tail` (a check's).
    #[default]
    Tail,
    /// All of stdout from its start, up to `max_bytes`, as `stdout` (past it the rest is read
    /// and dropped, and `truncated` is set); stderr's last 16 KiB apart, as `stderr_tail`. A
    /// command reviewer's answer.
    Whole {
        /// The most of stdout kept: at most [`OutputKeep::MAX_WHOLE_BYTES`].
        max_bytes: u32,
    },
}

impl OutputKeep {
    /// The largest `max_bytes` a `whole` may ask for: 1 MiB.
    pub(crate) const MAX_WHOLE_BYTES: u32 = 1024 * 1024;

    /// Whether it is the default, [`OutputKeep::Tail`].
    #[must_use]
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if passes a reference"
    )]
    pub(crate) fn is_tail(&self) -> bool {
        matches!(self, Self::Tail)
    }
}

/// One file of a `stage` request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StagedFile {
    /// Its name, `^[A-Za-z0-9._-]+$`, not `.` or `..`.
    pub name: String,
    /// Its bytes, base64.
    pub base64: String,
}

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

/// What a `transcript` reply says, and the call it names: the domain's, as the helper
/// parses it (`domain::transcript`).
pub use crate::domain::transcript::PendingCall;
pub(crate) use crate::domain::transcript::TranscriptTail;

/// One call to run: what an `exec` carries besides its id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Exec {
    /// The tool name (`claude`, `gh` or `git`) and its arguments.
    pub argv: Vec<String>,
    /// A clone of the last `clones` reply, or a folder inside one.
    pub cwd: PathBuf,
    /// Variables to set, applied after `env_remove`, so a name in both is set.
    pub env: BTreeMap<String, String>,
    /// Variables to unset.
    pub env_remove: Vec<String>,
    /// The bytes for the call's stdin, base64; without it stdin is empty.
    pub stdin: Option<String>,
    /// How long the call may run before its process group is killed.
    pub timeout_ms: u64,
    /// The call starts in a session of its own (`setsid`, Unix), and only its own process is
    /// stopped: nothing it leaves running is killed at its end, at a `cancel` or at the
    /// helper's exit. For `claude --bg` until claim 1 passes on both OSes (D13); a pass
    /// removes it in 3c. Ignored on Windows (a Windows host is phase 4).
    #[serde(default)]
    pub detached: bool,
}

impl Exec {
    /// The engine's fixed call `argv` in `cwd`, for at most `timeout`: no variables changed, an
    /// empty stdin, not detached.
    #[must_use]
    pub(crate) fn fixed(argv: Vec<String>, cwd: &Path, timeout: Duration) -> Self {
        Self {
            argv,
            cwd: cwd.to_path_buf(),
            env: BTreeMap::new(),
            env_remove: Vec::new(),
            stdin: None,
            timeout_ms: u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
            detached: false,
        }
    }
}

/// One frame from the helper.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum HelperReply {
    /// The answer to `hello`.
    Hello {
        /// The request's id.
        id: String,
        /// The helper protocol the helper speaks.
        protocol: u32,
        /// The helper's build version.
        version: String,
        /// `std::env::consts::OS` of the helper.
        os: String,
        /// `std::env::consts::ARCH` of the helper.
        arch: String,
    },
    /// The answer to `probe`.
    Probe {
        /// The request's id.
        id: String,
        /// What was found.
        #[serde(flatten)]
        probe: Probe,
    },
    /// The answer to `auth`.
    Auth {
        /// The request's id.
        id: String,
        /// The login states.
        #[serde(flatten)]
        auth: Auth,
    },
    /// The answer to `clones`: every clone under the roots, in scan order, and each root
    /// with whether it is a folder.
    Clones {
        /// The request's id.
        id: String,
        /// What the scan found.
        #[serde(flatten)]
        scan: CloneScan,
    },
    /// A chunk of a call's output.
    Out {
        /// The call's id.
        id: String,
        /// Which of its streams.
        stream: Stream,
        /// The bytes, base64.
        base64: String,
    },
    /// The end of a call, after its last `out`.
    Exit {
        /// The call's id.
        id: String,
        /// Its exit code; none when a signal ended it.
        code: Option<i32>,
        /// The signal that ended it (Unix only).
        signal: Option<i32>,
        /// Killed for running past its `timeout_ms`.
        timed_out: bool,
        /// The last 64 KiB of a `serve`'s stderr, the last 16 KiB of a `whole` `command`'s, or
        /// why a `command`'s program did not run (`<program> not found on this machine's
        /// PATH`); none on an `exec`, whose output is streamed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stderr_tail: Option<String>,
        /// The last 16 KiB of a `tail` `command`'s or (engine 0.7.1, issue #9) a `serve`'s
        /// stdout and stderr, interleaved as read; none on a `whole` one, an `exec`, and a
        /// `serve` of an older helper.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tail: Option<String>,
        /// A `whole` `command`'s stdout from its start, up to its `max_bytes`; none on any
        /// other call.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stdout: Option<String>,
        /// A `whole` `command`'s stdout went past its `max_bytes`: `stdout` is its start only.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        truncated: bool,
        /// A `clone`'s new folder; none on any other call.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<PathBuf>,
    },
    /// What a running `login` printed for the user: the sign-in's address and its one-time
    /// code, each when the output named it.
    Prompt {
        /// The call's id.
        id: String,
        /// The address to open in the browser.
        url: Option<String>,
        /// The one-time code to type there.
        code: Option<String>,
    },
    /// A `serve`'s process runs.
    Started {
        /// The call's id.
        id: String,
        /// Its pid.
        pid: u32,
    },
    /// The answer to `transcript`.
    Transcript {
        /// The request's id.
        id: String,
        /// What the tail says.
        #[serde(flatten)]
        tail: TranscriptTail,
    },
    /// The answer to `purge`: what it deleted, none when nothing was there.
    Purged {
        /// The request's id.
        id: String,
        /// Each file and folder deleted, in order.
        removed: Vec<PathBuf>,
    },
    /// The answer to `trust`: the key as the file holds it after the request.
    Trust {
        /// The request's id.
        id: String,
        /// `projects[<path>].hasTrustDialogAccepted` is `true`.
        trusted: bool,
    },
    /// The answer to `read`.
    Read {
        /// The request's id.
        id: String,
        /// A file was found within the size asked.
        found: bool,
        /// The file found: the request's path with each `*` expanded.
        path: Option<PathBuf>,
        /// Its bytes, base64.
        base64: Option<String>,
    },
    /// The answer to `ports`.
    Ports {
        /// The request's id.
        id: String,
        /// The ports that accepted, in the request's order.
        listening: Vec<u16>,
    },
    /// The answer to `stage`.
    Stage {
        /// The request's id.
        id: String,
        /// The absolute path of each file, in the request's order.
        paths: Vec<PathBuf>,
    },
    /// The answer to `room`.
    Room {
        /// The request's id.
        id: String,
        /// What the machine has free.
        room: Room,
    },
    /// The answer to `stages`: each folder of the stage folder, in name order.
    Stages {
        /// The request's id.
        id: String,
        /// The folders.
        stages: Vec<StageInfo>,
    },
    /// The answer to `sizes`, one per path in the request's order: none for a path that is not
    /// there, cannot be read, or whose walk ran past the request's 10 s.
    Sizes {
        /// The request's id.
        id: String,
        /// The bytes under each path.
        bytes: Vec<Option<u64>>,
    },
    /// The answer to `procs`.
    Procs {
        /// The request's id.
        id: String,
        /// Each process found, by pid.
        procs: Vec<ProcInfo>,
        /// The helper can read working folders on its OS (not on Windows): false means
        /// unknown, never none.
        supported: bool,
    },
    /// The answer to `token`.
    Token {
        /// The request's id.
        id: String,
        /// `gh`'s token. Never logged: this type's `Debug` leaves it out.
        token: String,
    },
    /// A request refused or failed.
    Error {
        /// The request's id; none when the line could not be read as a request.
        id: Option<String>,
        /// What kind of failure.
        code: HelperErrorCode,
        /// The reason, for the log.
        message: String,
    },
}

impl HelperRequest {
    /// The id a reply to this request carries: every request's but `cancel`'s, which names
    /// a running call and has no reply of its own.
    #[must_use]
    pub(crate) fn reply_id(&self) -> Option<&str> {
        match self {
            Self::Hello { id, .. }
            | Self::Probe { id, .. }
            | Self::Auth { id }
            | Self::Clones { id, .. }
            | Self::Exec { id, .. }
            | Self::Token { id }
            | Self::Transcript { id, .. }
            | Self::Purge { id, .. }
            | Self::Trust { id, .. }
            | Self::Read { id, .. }
            | Self::Ports { id, .. }
            | Self::Stage { id, .. }
            | Self::Room { id, .. }
            | Self::Stages { id }
            | Self::Unstage { id, .. }
            | Self::Sizes { id, .. }
            | Self::Procs { id, .. }
            | Self::Serve { id, .. }
            | Self::Command { id, .. }
            | Self::Install { id, .. }
            | Self::Login { id, .. }
            | Self::Clone { id, .. } => Some(id),
            Self::Cancel { .. } | Self::Input { .. } => None,
        }
    }
}

impl HelperReply {
    /// The frame's `type`, for logs that must not print the frame.
    #[must_use]
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::Hello { .. } => "hello",
            Self::Probe { .. } => "probe",
            Self::Auth { .. } => "auth",
            Self::Clones { .. } => "clones",
            Self::Out { .. } => "out",
            Self::Exit { .. } => "exit",
            Self::Token { .. } => "token",
            Self::Started { .. } => "started",
            Self::Prompt { .. } => "prompt",
            Self::Transcript { .. } => "transcript",
            Self::Purged { .. } => "purged",
            Self::Trust { .. } => "trust",
            Self::Read { .. } => "read",
            Self::Ports { .. } => "ports",
            Self::Stage { .. } => "stage",
            Self::Room { .. } => "room",
            Self::Stages { .. } => "stages",
            Self::Sizes { .. } => "sizes",
            Self::Procs { .. } => "procs",
            Self::Error { .. } => "error",
        }
    }

    /// The id of the call or request the frame belongs to; none for an `error` that ends no
    /// call.
    #[must_use]
    pub(crate) fn call_id(&self) -> Option<&str> {
        match self {
            Self::Hello { id, .. }
            | Self::Probe { id, .. }
            | Self::Auth { id, .. }
            | Self::Clones { id, .. }
            | Self::Out { id, .. }
            | Self::Exit { id, .. }
            | Self::Started { id, .. }
            | Self::Prompt { id, .. }
            | Self::Transcript { id, .. }
            | Self::Purged { id, .. }
            | Self::Trust { id, .. }
            | Self::Read { id, .. }
            | Self::Ports { id, .. }
            | Self::Stage { id, .. }
            | Self::Room { id, .. }
            | Self::Stages { id, .. }
            | Self::Sizes { id, .. }
            | Self::Procs { id, .. }
            | Self::Token { id, .. }
            | Self::Error { id: Some(id), .. } => Some(id),
            Self::Error { id: None, .. } => None,
        }
    }
}

/// Every field but a token's value, so a `{:?}` in a log can never print it.
impl std::fmt::Debug for HelperReply {
    #[expect(clippy::too_many_lines, reason = "one arm per frame, each its fields")]
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Hello {
                id,
                protocol,
                version,
                os,
                arch,
            } => f
                .debug_struct("Hello")
                .field("id", id)
                .field("protocol", protocol)
                .field("version", version)
                .field("os", os)
                .field("arch", arch)
                .finish(),
            Self::Probe { id, probe } => f
                .debug_struct("Probe")
                .field("id", id)
                .field("probe", probe)
                .finish(),
            Self::Auth { id, auth } => f
                .debug_struct("Auth")
                .field("id", id)
                .field("auth", auth)
                .finish(),
            Self::Clones { id, scan } => f
                .debug_struct("Clones")
                .field("id", id)
                .field("scan", scan)
                .finish(),
            Self::Out { id, stream, base64 } => f
                .debug_struct("Out")
                .field("id", id)
                .field("stream", stream)
                .field("bytes", &base64.len())
                .finish(),
            Self::Exit {
                id,
                code,
                signal,
                timed_out,
                stderr_tail,
                tail,
                stdout,
                truncated,
                path,
            } => f
                .debug_struct("Exit")
                .field("id", id)
                .field("code", code)
                .field("signal", signal)
                .field("timed_out", timed_out)
                .field("stderr_tail", &stderr_tail.as_ref().map(String::len))
                .field("tail", &tail.as_ref().map(String::len))
                .field("stdout", &stdout.as_ref().map(String::len))
                .field("truncated", truncated)
                .field("path", path)
                .finish(),
            Self::Prompt { id, url, code } => f
                .debug_struct("Prompt")
                .field("id", id)
                .field("url", url)
                .field("code", &code.as_ref().map(|_| "…"))
                .finish(),
            Self::Started { id, pid } => f
                .debug_struct("Started")
                .field("id", id)
                .field("pid", pid)
                .finish(),
            Self::Transcript { id, tail } => f
                .debug_struct("Transcript")
                .field("id", id)
                .field("found", &tail.found)
                .field("last_text", &tail.last_text.as_ref().map(String::len))
                .field("pending", &tail.pending.as_ref().map(|call| &call.tool))
                .finish(),
            Self::Purged { id, removed } => f
                .debug_struct("Purged")
                .field("id", id)
                .field("removed", removed)
                .finish(),
            Self::Trust { id, trusted } => f
                .debug_struct("Trust")
                .field("id", id)
                .field("trusted", trusted)
                .finish(),
            Self::Read {
                id,
                found,
                path,
                base64,
            } => f
                .debug_struct("Read")
                .field("id", id)
                .field("found", found)
                .field("path", path)
                .field("bytes", &base64.as_ref().map(String::len))
                .finish(),
            Self::Ports { id, listening } => f
                .debug_struct("Ports")
                .field("id", id)
                .field("listening", listening)
                .finish(),
            Self::Stage { id, paths } => f
                .debug_struct("Stage")
                .field("id", id)
                .field("paths", paths)
                .finish(),
            Self::Room { id, room } => f
                .debug_struct("Room")
                .field("id", id)
                .field("room", room)
                .finish(),
            Self::Stages { id, stages } => f
                .debug_struct("Stages")
                .field("id", id)
                .field("stages", &stages.len())
                .finish(),
            Self::Sizes { id, bytes } => f
                .debug_struct("Sizes")
                .field("id", id)
                .field("bytes", bytes)
                .finish(),
            Self::Procs {
                id,
                procs,
                supported,
            } => f
                .debug_struct("Procs")
                .field("id", id)
                .field("procs", &procs.len())
                .field("supported", supported)
                .finish(),
            Self::Token { id, .. } => f
                .debug_struct("Token")
                .field("id", id)
                .finish_non_exhaustive(),
            Self::Error { id, code, message } => f
                .debug_struct("Error")
                .field("id", id)
                .field("code", code)
                .field("message", message)
                .finish(),
        }
    }
}

/// What a probe found: each tool's path and version (none when it is not there), and the
/// helper's home folder.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Probe {
    /// `claude`.
    pub claude: Option<ToolInfo>,
    /// `gh`.
    pub gh: Option<ToolInfo>,
    /// `git`.
    pub git: Option<ToolInfo>,
    /// The helper's home folder.
    #[ts(type = "string | null")]
    pub home: Option<PathBuf>,
    /// The `PATH` folders the helper searched, in order: the command `PATH`'s (the user's
    /// interactive shell's, else the helper's own, issue #24) then `~/.local/bin`, absolute
    /// ones, without those under `/mnt/` in WSL, and in UTF-8. A rating's and a Worker's `PATH`
    /// are built from them (Ruling B10). Settings › Machines shows them (protocol 15, helper 8);
    /// omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<String>>")]
    pub path: Vec<PathBuf>,
    /// Where [`Probe::path`] came from (issue #24): the user's interactive shell, or the
    /// helper's own environment when the shell gave none (and on Windows). None from a helper
    /// of protocol 7.
    #[serde(default, rename = "pathFrom", skip_serializing_if = "Option::is_none")]
    #[ts(rename = "pathFrom", optional)]
    pub path_from: Option<PathFrom>,
    /// The helper's own `PATH` is launchd's (`/usr/bin:/bin:/usr/sbin:/sbin`): Jarvis started
    /// from the Dock, Finder or Spotlight, without the user's shell's `PATH` (issue #24).
    /// Omitted when false, and false from a helper of protocol 7.
    #[serde(
        default,
        rename = "startedWithoutShellPath",
        skip_serializing_if = "std::ops::Not::not"
    )]
    #[ts(rename = "startedWithoutShellPath", optional, as = "Option<bool>")]
    pub started_without_shell_path: bool,
    /// The helper's `claude` config folder: `$CLAUDE_CONFIG_DIR` when set, else
    /// `<home>/.claude` (Ruling 2A-P5), from which the engine builds skill and transcript
    /// paths. Not for the HUD: `to_wire` leaves it out, as `path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub config: Option<PathBuf>,
    /// The helper's clock as it answered, which the controller checks at each probe (spec §4.6);
    /// none is no check. Not for the HUD: `HostFacts::apply` drops it, so it reaches no snapshot
    /// and a new clock alone is no new fact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub now: Option<Timestamp>,
    /// The command reviewers found on the command `PATH` (the user's interactive shell's, as a
    /// `command` runs on), by name: `codex` and `gemini`, each only when found. Omitted when
    /// none is, so a HUD built before it reads none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(optional, as = "Option<BTreeMap<String, ToolInfo>>")]
    pub reviewers: BTreeMap<String, ToolInfo>,
    /// `ANTHROPIC_API_KEY` or `ANTHROPIC_AUTH_TOKEN` is set in the machine's interactive
    /// environment (user-flow P5, D16): whether only, never the value. A helper of protocol 6
    /// reads none.
    #[serde(default, rename = "apiKey")]
    #[ts(rename = "apiKey")]
    pub api_key: bool,
}

/// Where a probe's `PATH` came from (issue #24).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum PathFrom {
    /// The user's interactive shell's (`$SHELL -ilc`, read once at `hello`): what a check runs
    /// on.
    Shell,
    /// The helper's own environment: the shell gave none (it failed, ran past its 10 s or
    /// printed no value), or Windows, which has no shell to ask.
    Own,
}

/// A tool a probe found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ToolInfo {
    /// Its absolute path.
    #[ts(type = "string")]
    pub path: PathBuf,
    /// The first line of its `--version`, or none when that failed.
    pub version: Option<String>,
}

/// The login states `auth` reads.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Auth {
    /// `claude auth status`.
    pub claude: ClaudeAuth,
    /// `gh auth status`.
    pub gh: GhAuth,
}

/// `claude`'s login state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct ClaudeAuth {
    /// `claude auth status --json` exited 0 with `loggedIn: true`.
    pub logged_in: bool,
    /// The account it is signed in with, when its output names one (user-flow P5). A helper
    /// of protocol 6 reads none.
    #[serde(default)]
    pub account: Option<String>,
}

/// `gh`'s login state on github.com.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct GhAuth {
    /// `gh auth status` exited 0.
    pub logged_in: bool,
    /// The account it is logged in with, when its output names one.
    pub login: Option<String>,
}

/// One of a call's output streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stream {
    /// Its stdout.
    Stdout,
    /// Its stderr.
    Stderr,
}

/// Why a request failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelperErrorCode {
    /// Not allowed: a program other than `claude`, `gh` or `git`, or a `cwd` outside the
    /// scanned clones.
    Refused,
    /// The tool was not found by the last probe, or no probe ran yet.
    NotFound,
    /// The line is not a request, or a request is malformed (bad base64, a running id).
    Protocol,
    /// Running the call failed.
    Io,
    /// A `cancel` ended the pending request.
    Cancelled,
    /// The helper is exiting (its stdin ended, or SIGTERM) and stopped the call: the call did
    /// not end by itself, and the helper is going.
    Exiting,
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use serde_json::json;

    use super::{
        CommandCall, Exec, HelperReply, HelperRequest, OutputKeep, Probe, Stream, ToolInfo,
    };

    #[test]
    fn an_exec_request_is_flat_and_camel_case_on_the_wire() {
        let request = HelperRequest::Exec {
            id: "c-1".to_owned(),
            exec: Exec {
                argv: vec!["git".to_owned(), "status".to_owned()],
                cwd: PathBuf::from("/r/acme-demo"),
                env: BTreeMap::from([("LANG".to_owned(), "C".to_owned())]),
                env_remove: vec!["GH_TOKEN".to_owned()],
                stdin: None,
                timeout_ms: 1000,
                detached: true,
            },
        };
        let wire = json!({
            "type": "exec", "id": "c-1", "argv": ["git", "status"], "cwd": "/r/acme-demo",
            "env": {"LANG": "C"}, "envRemove": ["GH_TOKEN"], "stdin": null, "timeoutMs": 1000,
            "detached": true
        });
        assert_eq!(serde_json::to_value(&request).unwrap(), wire);
        assert_eq!(
            serde_json::from_value::<HelperRequest>(wire).unwrap(),
            request
        );
    }

    #[test]
    fn replies_are_camel_case_on_the_wire() {
        let exit = HelperReply::Exit {
            id: "c-1".to_owned(),
            code: None,
            signal: Some(9),
            timed_out: true,
            stderr_tail: None,
            tail: None,
            stdout: None,
            truncated: false,
            path: None,
        };
        assert_eq!(
            serde_json::to_value(&exit).unwrap(),
            json!({"type": "exit", "id": "c-1", "code": null, "signal": 9, "timedOut": true})
        );
        let probe = HelperReply::Probe {
            id: "p".to_owned(),
            probe: Probe {
                git: Some(ToolInfo {
                    path: PathBuf::from("/usr/bin/git"),
                    version: Some("git version 2.50.0".to_owned()),
                }),
                ..Probe::default()
            },
        };
        let wire = json!({
            "type": "probe", "id": "p", "claude": null, "gh": null,
            "git": {"path": "/usr/bin/git", "version": "git version 2.50.0"}, "home": null,
            "apiKey": false
        });
        assert_eq!(serde_json::to_value(&probe).unwrap(), wire);
        assert_eq!(serde_json::from_value::<HelperReply>(wire).unwrap(), probe);
        let at_noon = HelperReply::Probe {
            id: "p".to_owned(),
            probe: Probe {
                now: Some(crate::domain::Timestamp::new("2026-11-09T12:00:00.000Z").unwrap()),
                ..Probe::default()
            },
        };
        assert_eq!(
            serde_json::to_value(&at_noon).unwrap()["now"],
            "2026-11-09T12:00:00.000Z"
        );
        let out = HelperReply::Out {
            id: "c-1".to_owned(),
            stream: Stream::Stderr,
            base64: String::new(),
        };
        assert_eq!(serde_json::to_value(&out).unwrap()["stream"], "stderr");
    }

    #[test]
    fn the_purge_frames_are_camel_case_on_the_wire() {
        let request = json!({"type": "purge", "id": "p", "sessionId": "s-1", "cwd": "/r/w"});
        let read: HelperRequest = serde_json::from_value(request.clone()).unwrap();
        assert_eq!(read.reply_id(), Some("p"));
        assert_eq!(serde_json::to_value(&read).unwrap(), request);
        let reply = json!({"type": "purged", "id": "p", "removed": ["/c/projects/-r-w/s-1.jsonl"]});
        let read: HelperReply = serde_json::from_value(reply.clone()).unwrap();
        assert_eq!((read.kind(), read.call_id()), ("purged", Some("p")));
        assert_eq!(serde_json::to_value(&read).unwrap(), reply);
    }

    #[test]
    fn the_protocol_3_frames_are_camel_case_on_the_wire() {
        // An `exec` of an older controller has no `detached`: it is a plain one.
        let plain = json!({
            "type": "exec", "id": "c", "argv": ["git"], "cwd": "/r", "env": {},
            "envRemove": [], "stdin": null, "timeoutMs": 1
        });
        let HelperRequest::Exec { exec, .. } = serde_json::from_value(plain).unwrap() else {
            panic!("not an exec");
        };
        assert!(!exec.detached);
        for wire in [
            json!({"type": "transcript", "id": "t", "sessionId": "s-1", "cwd": "/r"}),
            json!({"type": "trust", "id": "t", "path": "/r", "set": true}),
            json!({"type": "read", "id": "r", "path": "/c/skills/x/SKILL.md", "maxBytes": 10}),
            json!({"type": "ports", "id": "p", "ports": [5173]}),
            json!({"type": "stage", "id": "s", "folder": "f", "files": [{"name": "a", "base64": ""}]}),
            json!({"type": "serve", "id": "s", "argv": ["npm", "run", "dev"], "cwd": "/r"}),
        ] {
            let request: HelperRequest = serde_json::from_value(wire.clone()).unwrap();
            assert_eq!(serde_json::to_value(&request).unwrap(), wire);
        }
        for wire in [
            json!({"type": "started", "id": "s", "pid": 7}),
            json!({"type": "transcript", "id": "t", "found": true, "lastText": "PR: x",
                   "pending": {"tool": "Bash", "input": {"command": "ls"}, "cwd": null},
                   "ended": false, "tokens": 0}),
            json!({"type": "trust", "id": "t", "trusted": false}),
            json!({"type": "read", "id": "r", "found": false, "path": null, "base64": null}),
            json!({"type": "ports", "id": "p", "listening": []}),
            json!({"type": "stage", "id": "s", "paths": ["/s/a"]}),
            json!({"type": "exit", "id": "s", "code": 1, "signal": null, "timedOut": false,
                   "stderrTail": "boom"}),
            json!({"type": "probe", "id": "p", "claude": null, "gh": null, "git": null,
                   "home": "/h", "config": "/h/.claude", "apiKey": false}),
        ] {
            let reply: HelperReply = serde_json::from_value(wire.clone()).unwrap();
            assert_eq!(serde_json::to_value(&reply).unwrap(), wire);
            assert_eq!(reply.kind(), wire["type"]);
        }
    }

    fn command_of(request: &HelperRequest) -> CommandCall {
        let HelperRequest::Command { command, .. } = request else {
            panic!("not a command");
        };
        command.clone()
    }

    #[test]
    fn the_protocol_5_command_and_its_exit_are_camel_case_on_the_wire() {
        let request = HelperRequest::Command {
            id: "k".to_owned(),
            command: CommandCall {
                argv: vec!["npm".to_owned(), "test".to_owned()],
                cwd: PathBuf::from("/r/acme-demo/.claude/worktrees/gh-1"),
                timeout_ms: 1_200_000,
                env: BTreeMap::new(),
                env_remove: Vec::new(),
                stdin: None,
                output: OutputKeep::Tail,
            },
        };
        let wire = json!({
            "type": "command", "id": "k", "argv": ["npm", "test"],
            "cwd": "/r/acme-demo/.claude/worktrees/gh-1", "timeoutMs": 1_200_000
        });
        assert_eq!(serde_json::to_value(&request).unwrap(), wire);
        assert_eq!(
            serde_json::from_value::<HelperRequest>(wire).unwrap(),
            request
        );
        assert_eq!(request.reply_id(), Some("k"));
        // R23: the environment the check runs under, as an `exec`'s.
        let with_env = HelperRequest::Command {
            id: "k".to_owned(),
            command: CommandCall {
                env: BTreeMap::from([("GH_CONFIG_DIR".to_owned(), "/s/gh".to_owned())]),
                env_remove: vec!["GH_TOKEN".to_owned()],
                ..command_of(&request)
            },
        };
        let wire = json!({
            "type": "command", "id": "k", "argv": ["npm", "test"],
            "cwd": "/r/acme-demo/.claude/worktrees/gh-1", "timeoutMs": 1_200_000,
            "env": {"GH_CONFIG_DIR": "/s/gh"}, "envRemove": ["GH_TOKEN"]
        });
        assert_eq!(serde_json::to_value(&with_env).unwrap(), wire);
        assert_eq!(
            serde_json::from_value::<HelperRequest>(wire).unwrap(),
            with_env
        );
        let exit = HelperReply::Exit {
            id: "k".to_owned(),
            code: Some(1),
            signal: None,
            timed_out: false,
            stderr_tail: None,
            tail: Some("1 failed".to_owned()),
            stdout: None,
            truncated: false,
            path: None,
        };
        let wire = json!({"type": "exit", "id": "k", "code": 1, "signal": null,
                          "timedOut": false, "tail": "1 failed"});
        assert_eq!(serde_json::to_value(&exit).unwrap(), wire);
        assert_eq!(serde_json::from_value::<HelperReply>(wire).unwrap(), exit);
        assert!(
            !format!("{exit:?}").contains("1 failed"),
            "the tail's length only"
        );
    }

    /// Helper 6: a command reviewer's call, its prompt on stdin as text and its stdout kept
    /// whole; its `exit` with `stdout`, `truncated` and the stderr's tail.
    #[test]
    fn the_protocol_6_command_carries_stdin_and_whole_output() {
        let request = HelperRequest::Command {
            id: "k".to_owned(),
            command: CommandCall {
                argv: vec!["codex".to_owned(), "exec".to_owned(), "-".to_owned()],
                cwd: PathBuf::from("/r/acme-demo"),
                timeout_ms: 600_000,
                env: BTreeMap::new(),
                env_remove: Vec::new(),
                stdin: Some("Review the change.".to_owned()),
                output: OutputKeep::Whole { max_bytes: 65_536 },
            },
        };
        let wire = json!({
            "type": "command", "id": "k", "argv": ["codex", "exec", "-"],
            "cwd": "/r/acme-demo", "timeoutMs": 600_000, "stdin": "Review the change.",
            "output": {"kind": "whole", "maxBytes": 65_536}
        });
        assert_eq!(serde_json::to_value(&request).unwrap(), wire);
        assert_eq!(
            serde_json::from_value::<HelperRequest>(wire).unwrap(),
            request
        );
        let exit = HelperReply::Exit {
            id: "k".to_owned(),
            code: Some(0),
            signal: None,
            timed_out: false,
            stderr_tail: Some("a warning".to_owned()),
            tail: None,
            stdout: Some("END FINDINGS".to_owned()),
            truncated: true,
            path: None,
        };
        let wire = json!({"type": "exit", "id": "k", "code": 0, "signal": null,
                          "timedOut": false, "stderrTail": "a warning",
                          "stdout": "END FINDINGS", "truncated": true});
        assert_eq!(serde_json::to_value(&exit).unwrap(), wire);
        assert_eq!(serde_json::from_value::<HelperReply>(wire).unwrap(), exit);
        assert!(
            !format!("{exit:?}").contains("END FINDINGS"),
            "lengths only"
        );
    }

    #[test]
    fn a_token_reply_never_shows_its_value_in_debug() {
        let reply = HelperReply::Token {
            id: "t".to_owned(),
            token: "gho_fake".to_owned(),
        };
        assert!(!format!("{reply:?}").contains("gho_fake"));
    }

    /// Helper 7 (user flow P5, Task 1): the `install`, `login`, `input` and `clone` requests,
    /// the `prompt` reply, `exit`'s `path`, the probe's `apiKey` and the agent tool's account,
    /// each read and written back as it came.
    #[test]
    fn the_helper_7_frames_round_trip() {
        for wire in [
            json!({"type": "install", "id": "i", "tool": "claude"}),
            json!({"type": "install", "id": "i", "tool": "gh", "base": "http://127.0.0.1:9/"}),
            json!({"type": "login", "id": "l", "tool": "gh"}),
            json!({"type": "input", "id": "l", "text": "ABCD-1234"}),
            json!({"type": "clone", "id": "c", "owner": "acme", "name": "demo",
                   "root": "/home/a/Repositories"}),
        ] {
            let request: HelperRequest = serde_json::from_value(wire.clone()).unwrap();
            assert_eq!(serde_json::to_value(&request).unwrap(), wire);
        }
        let input: HelperRequest =
            serde_json::from_value(json!({"type": "input", "id": "l", "text": "x"})).unwrap();
        assert_eq!(input.reply_id(), None, "an input names a running call");
        for wire in [
            json!({"type": "prompt", "id": "l", "url": "https://github.com/login/device",
                   "code": "ABCD-1234"}),
            json!({"type": "prompt", "id": "l", "url": null, "code": null}),
            json!({"type": "exit", "id": "c", "code": 0, "signal": null, "timedOut": false,
                   "tail": "Cloning into 'demo'...", "path": "/home/a/Repositories/demo"}),
            json!({"type": "probe", "id": "p", "claude": null, "gh": null, "git": null,
                   "home": "/h", "apiKey": true}),
            json!({"type": "auth", "id": "a",
                   "claude": {"loggedIn": true, "account": "dev@example.org"},
                   "gh": {"loggedIn": true, "login": "acme-dev"}}),
        ] {
            let reply: HelperReply = serde_json::from_value(wire.clone()).unwrap();
            assert_eq!(serde_json::to_value(&reply).unwrap(), wire);
            assert_eq!(reply.kind(), wire["type"]);
        }
        // A helper of protocol 6 sends neither: no API key, no account.
        let old: HelperReply = serde_json::from_value(json!({"type": "auth", "id": "a",
            "claude": {"loggedIn": true}, "gh": {"loggedIn": false, "login": null}}))
        .unwrap();
        let HelperReply::Auth { auth, .. } = old else {
            panic!("not an auth");
        };
        assert_eq!(auth.claude.account, None);
        let old: Probe =
            serde_json::from_value(json!({"claude": null, "gh": null, "git": null, "home": null}))
                .unwrap();
        assert!(!old.api_key);
    }

    /// Helper 10 (bounded resources): the `room`, `stages`, `unstage`, `sizes` and `procs`
    /// requests and replies, each read and written back as it came; `unstage` is answered
    /// `purged`.
    #[test]
    fn the_helper_10_frames_round_trip() {
        for wire in [
            json!({"type": "room", "id": "r", "folders": ["/home/user/code"]}),
            json!({"type": "stages", "id": "s"}),
            json!({"type": "unstage", "id": "u", "folder": "qa-run-acme-demo-7-1"}),
            json!({"type": "sizes", "id": "z", "paths": ["/home/user/code/acme-demo"]}),
            json!({"type": "procs", "id": "p", "roots": ["/home/user/code/acme-demo"]}),
        ] {
            let request: HelperRequest = serde_json::from_value(wire.clone()).unwrap();
            assert_eq!(serde_json::to_value(&request).unwrap(), wire);
            assert_eq!(request.reply_id(), wire["id"].as_str());
        }
        for wire in [
            json!({"type": "room", "id": "r", "room": {
                "disks": [{"folder": "/home/user/code", "free": 10, "total": 20}],
                "memory": {"available": 1, "total": 2, "pressureHigh": true}}}),
            json!({"type": "room", "id": "r", "room": {"disks": [], "memory": null}}),
            json!({"type": "stages", "id": "s", "stages": [
                {"folder": "plan-acme-demo-7", "bytes": 8, "modifiedMs": 1_793_534_400_000_u64}]}),
            json!({"type": "sizes", "id": "z", "bytes": [12, null]}),
            json!({"type": "procs", "id": "p", "procs": [
                {"pid": 7, "root": "/home/user/code/acme-demo", "command": "npm run dev"}],
                "supported": true}),
            json!({"type": "purged", "id": "u", "removed": []}),
        ] {
            let reply: HelperReply = serde_json::from_value(wire.clone()).unwrap();
            assert_eq!(serde_json::to_value(&reply).unwrap(), wire);
            assert_eq!(
                (reply.kind(), reply.call_id()),
                (wire["type"].as_str().unwrap(), wire["id"].as_str())
            );
        }
    }

    /// A process's command line can hold a secret: a `{:?}` prints a count.
    #[test]
    fn a_procs_reply_never_shows_a_command_in_debug() {
        let reply: HelperReply = serde_json::from_value(json!({"type": "procs", "id": "p",
            "procs": [{"pid": 7, "root": "/r", "command": "deploy --token=abc123"}],
            "supported": true}))
        .unwrap();
        assert!(!format!("{reply:?}").contains("abc123"), "{reply:?}");
    }

    /// Fix round 1 (M2): the pasted code of an `input` is never in a `{:?}`.
    #[test]
    fn an_input_hides_its_code_in_debug() {
        let input: HelperRequest =
            serde_json::from_value(json!({"type": "input", "id": "l", "text": "ABCD-1234"}))
                .unwrap();
        assert!(!format!("{input:?}").contains("ABCD"), "{input:?}");
    }

    /// D11: the clone frame names an owner and a name, never an address; the helper builds it.
    #[test]
    fn the_clone_frame_carries_an_owner_and_a_name_and_no_url() {
        let request = HelperRequest::Clone {
            id: "c".to_owned(),
            owner: "acme".to_owned(),
            name: "demo".to_owned(),
            root: PathBuf::from("/home/a/Repositories"),
        };
        let wire = serde_json::to_value(&request).unwrap();
        let mut keys: Vec<&str> = wire
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["id", "name", "owner", "root", "type"]);
        assert!(
            serde_json::from_value::<HelperRequest>(json!({"type": "clone", "id": "c",
                "url": "https://example.org/x.git", "root": "/h"}))
            .is_err(),
            "an address is no owner and name"
        );
    }
}
