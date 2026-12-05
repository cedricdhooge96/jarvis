//! An `ssh` host: the system's `ssh`, so the user's own ssh config, agent and `ProxyJump` work
//! unchanged.
//!
//! There is no argv over SSH: `ssh` joins its arguments and the remote shell splits them again
//! (spec §4.1). So every remote command is a fixed string of the engine's own, with no value
//! from settings or the network in it, and the alias goes after `--`, as one argv element.

use std::fs::File;
use std::io;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::process::{ChildStdout, Command};
use tokio::task::JoinSet;

use super::client::{END_WAIT, SSH_FAILED, last_reason, log_stderr};
#[cfg(windows)]
use super::wsl::CREATE_NO_WINDOW;
use super::{HelpersDir, HostError, Installed, Target, wsl};
use crate::domain::{TestStep, TestStepName};
use crate::lines::{Line, LineReader};

/// How long the helper may take to answer `hello`: past `ConnectTimeout` in [`SSH_OPTIONS`], so
/// a host that does not answer fails with ssh's own message.
pub(crate) const HELLO_TIMEOUT: Duration = Duration::from_secs(30);

/// The options of every `ssh` call. `BatchMode` means a key that needs a typed passphrase fails,
/// with ssh's own message as the reason.
pub(crate) const SSH_OPTIONS: &[&str] = &[
    "-T",
    "-o",
    "BatchMode=yes",
    "-o",
    "ServerAliveInterval=15",
    "-o",
    "ServerAliveCountMax=3",
    "-o",
    "ConnectTimeout=20",
    "-o",
    "StrictHostKeyChecking=accept-new",
];

/// The remote command that starts the helper. The remote shell expands `"$HOME"`, so no home is
/// read or quoted.
pub const HELPER_COMMAND: &str =
    "\"$HOME/.local/share/jarvis-app/bin/jarvis-engine\" host --login-env";

/// The one call of an install's look at a host: its `uname -sm`, then the helper's `--version` or
/// [`NO_HELPER`]. So its last two lines are these two whatever the helper did, and a shell startup
/// file's banner comes above them.
const LOOK_COMMAND: &str = "uname -sm; \"$HOME/.local/share/jarvis-app/bin/jarvis-engine\" --version 2>/dev/null || echo no-helper";

/// The last line of [`LOOK_COMMAND`] when the helper is missing or did not run.
const NO_HELPER: &str = "no-helper";

/// How long a copy of a cut upload must lie untouched before an install removes it: the longest
/// upload ([`INSTALL_TIMEOUT`], 10 minutes), so a second install's copy that is still coming in
/// stays (each write moves its modified time), and the sweep's minimum age.
const STALE_COPY_MINUTES: u64 = 10;

/// The install of a build of `bytes` bytes, the build on stdin: first the copies a cut upload left
/// (`jarvis-engine.new.<pid>`, a `kill` of the engine skips the `rm` below) that no write has touched
/// for [`STALE_COPY_MINUTES`], then a copy of this call's own next to the helper, its size checked,
/// then the rename that commits it. A killed `ssh` gives the remote `cat` a clean end (spec §4.1),
/// so only the count tells a cut upload from a whole one: it never replaces the helper. `$$` lets two installs run side by side. `bytes` is the engine's own number,
/// so this stays a fixed string with no value from settings or the network in it.
fn install_command(bytes: u64) -> String {
    format!(
        "find \"$HOME/.local/share/jarvis-app/bin\" -name 'jarvis-engine.new.*' -mmin +{STALE_COPY_MINUTES} -exec rm -f {{}} + 2>/dev/null; f=\"$HOME/.local/share/jarvis-app/bin/jarvis-engine.new.$$\"; mkdir -p \"$HOME/.local/share/jarvis-app/bin\" && cat > \"$f\" && test \"$(wc -c < \"$f\")\" -eq {bytes} && chmod 755 \"$f\" && mv -f \"$f\" \"$HOME/.local/share/jarvis-app/bin/jarvis-engine\" || {{ rm -f \"$f\"; exit 1; }}"
    )
}

/// How long an upload may take: a release build over a slow uplink. A dead link ends sooner, through
/// the `ServerAlive` options.
const INSTALL_TIMEOUT: Duration = Duration::from_secs(600);

/// The longest line of a remote command's stdout that is read; a longer one is no answer.
const MAX_ANSWER_LINE: usize = 64 * 1024;

/// The arguments of `ssh` that start the helper behind `alias`.
#[must_use]
pub(crate) fn helper_args(alias: &str) -> Vec<String> {
    command_args(alias, HELPER_COMMAND)
}

/// The remote command of a QA tunnel. It reads the stdin the engine holds, so the session lasts as
/// long as the engine does, however the engine ends (spec §4.8): `-N` reads no stdin, and an engine
/// killed by SIGKILL would leave that `ssh` holding the port.
const TUNNEL_COMMAND: &str = "cat";

/// The arguments of `ssh` that keep a QA tunnel open behind `alias`: `port` here is `port` on the
/// host (spec §4.8). `ControlPath=none` keeps the forward in this call: a user's `ControlMaster`
/// would set it up in the mux master, which keeps the port after this call ends (the helper's link
/// keeps the user's config). `ExitOnForwardFailure` makes a taken local port end the call rather than
/// hold a useless link.
#[must_use]
pub(crate) fn tunnel_args(alias: &str, port: u16) -> Vec<String> {
    let forward = format!("{port}:127.0.0.1:{port}");
    SSH_OPTIONS
        .iter()
        .copied()
        .chain([
            "-o",
            "ControlPath=none",
            "-o",
            "ExitOnForwardFailure=yes",
            "-L",
            forward.as_str(),
            "--",
            alias,
            TUNNEL_COMMAND,
        ])
        .map(str::to_owned)
        .collect()
}

/// The command of [`tunnel_args`] through `program`, the system's `ssh` but in a test, with no
/// console window on Windows. Its stdio is the caller's to set.
#[must_use]
pub(crate) fn tunnel_command(program: &Path, alias: &str, port: u16) -> Command {
    let mut command = Command::new(program);
    command.args(tunnel_args(alias, port));
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// The arguments of `ssh` that run the fixed `remote` behind `alias`.
fn command_args(alias: &str, remote: &str) -> Vec<String> {
    SSH_OPTIONS
        .iter()
        .copied()
        .chain(["--", alias, remote])
        .map(str::to_owned)
        .collect()
}

/// Makes sure the helper behind `alias` is this build (spec §4.3), through `program`, the system's
/// `ssh` but in a test: the machine's target and the helper's version from one call; when it is
/// another build or none, the target's build from `helpers` uploaded through stdin, and the version
/// again. `hello`'s protocol check comes after, at the connect. It says whether it uploaded.
///
/// # Errors
/// [`HostError::OutOfDate`] when the helper is not this build and `helpers` has no build for the
/// machine; [`HostError::UploadDidNotAnswer`] when the installed one still does not answer;
/// [`HostError::Install`] with why, when the machine has no build or an install step failed;
/// [`HostError::Gone`] when `ssh` itself failed;
/// [`HostError::Unanswered`] when a call took too long; [`HostError::Launch`] when `program` did not
/// start.
pub async fn ensure_helper(
    program: &Path,
    alias: &str,
    helpers: &HelpersDir,
) -> Result<Installed, HostError> {
    ready_helper(program, alias, Some(helpers), &mut |_| {}).await
}

/// [`ensure_helper`] as a connect runs it, telling `passed` the [`TestStepName::Reach`] and
/// [`TestStepName::Platform`] steps as they pass. With no `helpers` nothing goes up, for a host where
/// this build's upload did not answer: the machine and the helper are read as ever, so a helper the
/// user put there still connects.
///
/// # Errors
/// As [`ensure_helper`]; with no `helpers`, [`HostError::UploadDidNotAnswer`] when the helper is not
/// this build.
pub(super) async fn ready_helper(
    program: &Path,
    alias: &str,
    helpers: Option<&HelpersDir>,
    passed: &mut (impl FnMut(TestStep) + Send),
) -> Result<Installed, HostError> {
    let reply = look_reply(program, alias).await?;
    passed(TestStep::passed(TestStepName::Reach, "ssh connected"));
    let host = reply.host()?;
    let target = Target::of_uname(&host.uname).map_err(HostError::Install)?;
    passed(TestStep::passed(
        TestStepName::Platform,
        host.uname.as_str(),
    ));
    if host.is_this_build() {
        return Ok(Installed::Kept);
    }
    let Some(helpers) = helpers else {
        return Err(HostError::UploadDidNotAnswer);
    };
    let Some(build) = helpers.build_of(target) else {
        return Err(host.out_of_date());
    };
    tracing::info!(alias, target = target.triple(), "installing the helper");
    install(program, alias, &build).await?;
    let host = look_reply(program, alias).await?.host()?;
    if host.is_this_build() {
        Ok(Installed::Uploaded)
    } else {
        Err(HostError::UploadDidNotAnswer)
    }
}

/// What [`LOOK_COMMAND`] found.
#[derive(Debug, PartialEq, Eq)]
struct Host {
    /// Its `uname -sm`.
    uname: String,
    /// The helper's `--version`, when it ran.
    version: Option<String>,
}

impl Host {
    /// The answer in the last two of `lines`; none with fewer, when the remote shell did not get as
    /// far as `uname`.
    fn of_lines(lines: &[String]) -> Option<Self> {
        let [.., uname, version] = lines else {
            return None;
        };
        Some(Self {
            uname: uname.clone(),
            version: (version != NO_HELPER).then(|| version.clone()),
        })
    }

    fn is_this_build(&self) -> bool {
        self.version.as_deref().is_some_and(wsl::version_matches)
    }

    /// As a `wsl` host's stale helper reads on the host row.
    fn out_of_date(self) -> HostError {
        HostError::OutOfDate {
            helper: self.version.unwrap_or_else(|| "not installed".to_owned()),
        }
    }
}

/// Runs [`LOOK_COMMAND`] behind `alias`: a reply is `ssh` having got there, whatever the shell made
/// of the command.
async fn look_reply(program: &Path, alias: &str) -> Result<Reply, HostError> {
    let reply = call(program, alias, LOOK_COMMAND, None, HELLO_TIMEOUT).await?;
    if reply.ssh_failed() {
        return Err(reply.gone());
    }
    Ok(reply)
}

/// Runs [`install_command`] behind `alias` with `build` on its stdin.
async fn install(program: &Path, alias: &str, build: &Path) -> Result<(), HostError> {
    let unread = |error| HostError::Install(format!("could not read the helper build: {error}"));
    let file = File::open(build).map_err(unread)?;
    let bytes = file.metadata().map_err(unread)?.len();
    let remote = install_command(bytes);
    let reply = call(program, alias, &remote, Some(file), INSTALL_TIMEOUT).await?;
    if reply.ssh_failed() {
        return Err(reply.gone());
    }
    if reply.code == Some(0) {
        return Ok(());
    }
    let why = reply.reason().map_or_else(
        || "the upload was cut short or a step failed".to_owned(),
        str::to_owned,
    );
    Err(HostError::Install(format!(
        "could not install the helper: {why}"
    )))
}

/// What a finished `ssh` call left.
#[derive(Debug)]
struct Reply {
    /// Its exit code; none when a signal ended it.
    code: Option<i32>,
    /// The last two lines of its stdout.
    lines: Vec<String>,
    /// The last 4 KiB of its stderr, when it wrote anything.
    stderr_tail: Option<String>,
}

impl Reply {
    /// Whether `ssh` itself failed, or a signal ended it, rather than the remote command.
    fn ssh_failed(&self) -> bool {
        matches!(self.code, None | Some(SSH_FAILED))
    }

    fn gone(self) -> HostError {
        HostError::Gone {
            code: self.code,
            stderr_tail: self.stderr_tail,
        }
    }

    /// The remote shell's own last line.
    fn reason(&self) -> Option<&str> {
        self.stderr_tail.as_deref().and_then(last_reason)
    }

    /// What a [`LOOK_COMMAND`] that ended like this found. Exit 0 whatever the helper did, for a
    /// shell that ran it: on any other, what stdout holds is a banner, no answer.
    fn host(&self) -> Result<Host, HostError> {
        let answer = (self.code == Some(0))
            .then(|| Host::of_lines(&self.lines))
            .flatten();
        answer.ok_or_else(|| {
            HostError::Install(
                self.reason()
                    .unwrap_or("the host did not answer uname -sm")
                    .to_owned(),
            )
        })
    }
}

/// Runs the fixed `remote` behind `alias` to its end, within `limit`, with `build` on its stdin.
async fn call(
    program: &Path,
    alias: &str,
    remote: &str,
    build: Option<File>,
    limit: Duration,
) -> Result<Reply, HostError> {
    tokio::time::timeout(limit, call_to_end(program, alias, remote, build))
        .await
        .unwrap_or(Err(HostError::Unanswered(limit)))
}

/// [`call`] with no limit. `ssh` dies with it (`kill_on_drop`).
async fn call_to_end(
    program: &Path,
    alias: &str,
    remote: &str,
    build: Option<File>,
) -> Result<Reply, HostError> {
    // The file itself as `ssh`'s stdin: nothing to copy, and its end is the remote `cat`'s.
    let stdin = build.map_or_else(Stdio::null, Stdio::from);
    let mut command = Command::new(program);
    command
        .args(command_args(alias, remote))
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    let mut child = super::spawn(command).await.map_err(HostError::Launch)?;
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(HostError::Launch(io::Error::other("no stdio pipes")));
    };
    let lines = Arc::new(Mutex::new(Vec::new()));
    let tail = Arc::new(Mutex::new(String::new()));
    let mut readers = JoinSet::new();
    readers.spawn(keep_last_lines(stdout, Arc::clone(&lines)));
    readers.spawn(log_stderr("helper", stderr, child.id(), Arc::clone(&tail)));
    let code = child.wait().await.map_err(HostError::Launch)?.code();
    // The exit first and the pipes bounded after it, as `wait_with_output` would not: an ssh
    // connection master (`ControlPersist` in the user's config) keeps them open after ssh exits.
    let _ = tokio::time::timeout(END_WAIT, readers.join_all()).await;
    let lines = std::mem::take(&mut *lines.lock().unwrap_or_else(PoisonError::into_inner));
    let tail = tail.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(Reply {
        code,
        lines,
        stderr_tail: (!tail.trim().is_empty()).then(|| tail.clone()),
    })
}

/// The remote command that deletes the helper's one file (D3, P5-R2: an untick removes the
/// machine), and the copies a cut upload left beside it (`jarvis-engine.new.<pid>`, M4). Fixed,
/// as every remote command: the remote shell expands `"$HOME"` and the copies' pattern.
pub(crate) const REMOVE_COMMAND: &str = "rm -f \"$HOME/.local/share/jarvis-app/bin/jarvis-engine\" \"$HOME/.local/share/jarvis-app/bin/\"jarvis-engine.new.*";

/// How long the helper's delete may take: a machine that does not answer keeps its file.
const REMOVE_TIMEOUT: Duration = Duration::from_secs(30);

/// Deletes the helper's file behind `alias` through `program` (D3): once the machine is
/// removed from the list. A failure is a log line: the file stays, nothing else changes.
pub(crate) async fn remove_helper(program: &Path, alias: &str) {
    match call(program, alias, REMOVE_COMMAND, None, REMOVE_TIMEOUT).await {
        Ok(Reply { code: Some(0), .. }) => tracing::info!(alias, "the helper's file is deleted"),
        Ok(reply) => {
            tracing::warn!(alias, code = ?reply.code, "the helper's file was not deleted");
        }
        Err(error) => tracing::warn!(alias, %error, "the helper's file was not deleted"),
    }
}

/// How deep the `Include` files of the ssh config are followed.
const MAX_INCLUDE_DEPTH: usize = 4;

/// The desktop's ssh aliases (D15, `machine_setup::ssh_aliases`): read from `<home>/.ssh/config`
/// and the files its `Include` lines name (relative to `<home>/.ssh`, `~/…`, or absolute; a `*`
/// or `?` in the file name read as a pattern over its folder), minus `listed`. No file: none.
/// A read, never an ssh run.
#[must_use]
pub fn config_aliases(home: &Path, listed: &[String]) -> Vec<String> {
    let ssh = home.join(".ssh");
    let Ok(config) = std::fs::read_to_string(ssh.join("config")) else {
        return Vec::new();
    };
    let mut includes = Vec::new();
    if !included(home, &ssh, &config, 0, &mut includes) {
        return Vec::new();
    }
    crate::domain::machine_setup::ssh_aliases(&config, &includes, listed)
}

/// Reads the files `text`'s `Include` lines name into `includes`, depth first, in file order
/// (M8): a nested file's come after its own. False when a text does not parse.
fn included(
    home: &Path,
    ssh: &Path,
    text: &str,
    depth: usize,
    includes: &mut Vec<(std::path::PathBuf, String)>,
) -> bool {
    let Some(patterns) = crate::domain::machine_setup::include_patterns(text) else {
        return false;
    };
    if depth >= MAX_INCLUDE_DEPTH {
        return true;
    }
    for pattern in patterns {
        for path in included_files(home, ssh, &pattern) {
            if let Ok(text) = std::fs::read_to_string(&path) {
                includes.push((path, text.clone()));
                if !included(home, ssh, &text, depth + 1, includes) {
                    return false;
                }
            }
        }
    }
    true
}

/// The files one `Include` pattern names, in name order.
fn included_files(home: &Path, ssh: &Path, pattern: &str) -> Vec<std::path::PathBuf> {
    let path = match pattern.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if Path::new(pattern).is_absolute() => std::path::PathBuf::from(pattern),
        None => ssh.join(pattern),
    };
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return Vec::new();
    };
    if !name.contains(['*', '?']) {
        return vec![path];
    }
    let (Some(folder), name) = (path.parent(), name.to_owned()) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<std::path::PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|file| glob_matches(&name, file))
        })
        .map(|entry| entry.path())
        .collect();
    found.sort();
    found
}

/// Whether `name` matches `pattern`, whose `*` stands for any run of letters and `?` for one.
fn glob_matches(pattern: &str, name: &str) -> bool {
    let (pattern, name): (Vec<char>, Vec<char>) =
        (pattern.chars().collect(), name.chars().collect());
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, n));
                p += 1;
            }
            Some(&letter) if letter == '?' || letter == name[n] => {
                p += 1;
                n += 1;
            }
            _ => match star {
                Some((at, from)) => {
                    p = at + 1;
                    n = from + 1;
                    star = Some((at, from + 1));
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|letter| *letter == '*')
}

/// Keeps the last two lines of `stdout`: a banner above them can be of any length.
async fn keep_last_lines(stdout: ChildStdout, kept: Arc<Mutex<Vec<String>>>) {
    let mut lines = LineReader::new(stdout, MAX_ANSWER_LINE);
    while let Ok(Some(line)) = lines.next().await {
        let text = match line {
            Line::Text(text) => text,
            Line::NotUtf8(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Line::TooLong => String::new(),
        };
        let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.push(text);
        if kept.len() > 2 {
            kept.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    /// M8: the aliases of Include files come in file order, a nested file's after its own.
    #[test]
    fn include_files_keep_their_order() {
        let home = tempfile::tempdir().unwrap();
        let ssh = home.path().join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        std::fs::write(ssh.join("config"), "Include a b\nHost main\n").unwrap();
        std::fs::write(ssh.join("a"), "Include c\nHost a1\n").unwrap();
        std::fs::write(ssh.join("b"), "Host b1\n").unwrap();
        std::fs::write(ssh.join("c"), "Host c1\n").unwrap();
        assert_eq!(
            super::config_aliases(home.path(), &[]),
            ["main", "a1", "c1", "b1"]
        );
    }

    /// M4: the delete takes the copies a cut upload left beside the helper too.
    #[test]
    fn the_delete_takes_a_cut_uploads_copies() {
        assert!(super::REMOVE_COMMAND.ends_with("jarvis-engine.new.*"));
    }

    /// The `Include` patterns' file names: `*` any run, `?` one letter.
    #[test]
    fn an_include_pattern_matches_file_names() {
        assert!(super::glob_matches("*", "work"));
        assert!(super::glob_matches("*.conf", "a.conf"));
        assert!(!super::glob_matches("*.conf", "a.confx"));
        assert!(super::glob_matches("w?rk", "work"));
        assert!(!super::glob_matches("w?rk", "wrk"));
    }

    /// The helper's delete is one fixed command, with no value of the user's in it.
    #[test]
    fn the_helpers_delete_is_a_fixed_command_under_home() {
        assert_eq!(
            super::command_args("box", super::REMOVE_COMMAND)
                .last()
                .map(String::as_str),
            Some(super::REMOVE_COMMAND)
        );
    }

    use super::{HELPER_COMMAND, Host, LOOK_COMMAND, command_args, install_command};
    use crate::host::wsl;

    /// One helper location for every kind of host.
    #[test]
    fn the_helper_command_runs_the_helper_where_wsl_installs_it() {
        assert_eq!(
            HELPER_COMMAND,
            format!("\"{}\" host --login-env", wsl::helper_in("$HOME"))
        );
    }

    /// Spec §4.3, verbatim.
    #[test]
    fn the_look_prints_uname_then_the_version_or_a_mark() {
        assert_eq!(
            LOOK_COMMAND,
            r#"uname -sm; "$HOME/.local/share/jarvis-app/bin/jarvis-engine" --version 2>/dev/null || echo no-helper"#
        );
    }

    /// Spec §4.3, verbatim, with the engine's own byte count of the build.
    #[test]
    fn the_install_checks_the_bytes_before_it_renames_over_the_helper() {
        assert_eq!(
            install_command(1234),
            r#"find "$HOME/.local/share/jarvis-app/bin" -name 'jarvis-engine.new.*' -mmin +10 -exec rm -f {} + 2>/dev/null; f="$HOME/.local/share/jarvis-app/bin/jarvis-engine.new.$$"; mkdir -p "$HOME/.local/share/jarvis-app/bin" && cat > "$f" && test "$(wc -c < "$f")" -eq 1234 && chmod 755 "$f" && mv -f "$f" "$HOME/.local/share/jarvis-app/bin/jarvis-engine" || { rm -f "$f"; exit 1; }"#
        );
    }

    /// Task 15: an install first removes the copies a cut upload left (`jarvis-engine.new.<pid>`),
    /// each one older than the longest upload, and keeps a younger one: it may be a second install's,
    /// still coming in. It runs through `sh`, as the machine does.
    #[cfg(unix)]
    #[test]
    fn a_stale_new_helper_file_is_removed_before_an_install() {
        use std::io::Write as _;
        use std::process::{Command, Stdio};
        use std::time::{Duration, SystemTime};

        let home = tempfile::tempdir().unwrap();
        let bin = home.path().join(".local/share/jarvis-app/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let stale = bin.join("jarvis-engine.new.4242");
        let young = bin.join("jarvis-engine.new.4243");
        let other = bin.join("another-file.new.4244");
        for file in [&stale, &young, &other] {
            std::fs::write(file, b"cut").unwrap();
        }
        std::fs::File::options()
            .write(true)
            .open(&stale)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(3600))
            .unwrap();

        let mut child = Command::new("sh")
            .arg("-c")
            .arg(install_command(5))
            .env("HOME", home.path())
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"build").unwrap();
        assert!(child.wait().unwrap().success());

        assert!(!stale.exists(), "the stale copy is removed");
        assert!(young.exists(), "a young copy may be another install's");
        assert!(other.exists(), "only the helper's own copies go");
        assert_eq!(std::fs::read(bin.join("jarvis-engine")).unwrap(), b"build");
    }

    #[test]
    fn a_remote_command_goes_after_the_alias_as_one_argument() {
        let args = command_args("acme-box", LOOK_COMMAND);
        assert_eq!(
            args[args.len() - 3..],
            ["--", "acme-box", LOOK_COMMAND].map(str::to_owned)
        );
    }

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|&line| line.to_owned()).collect()
    }

    #[test]
    fn the_answer_is_read_from_the_last_two_lines_under_a_banner() {
        assert_eq!(
            Host::of_lines(&lines(&["Linux x86_64", "jarvis-engine 0.0.1"])),
            Some(Host {
                uname: "Linux x86_64".to_owned(),
                version: Some("jarvis-engine 0.0.1".to_owned()),
            })
        );
        assert_eq!(
            Host::of_lines(&lines(&["Darwin arm64", "no-helper"])),
            Some(Host {
                uname: "Darwin arm64".to_owned(),
                version: None,
            })
        );
    }

    #[test]
    fn fewer_than_two_lines_are_no_answer() {
        assert_eq!(Host::of_lines(&lines(&["no-helper"])), None);
        assert_eq!(Host::of_lines(&[]), None);
    }

    /// Spec §4.8: the launcher's options, then the forward, the alias after `--` as one element.
    #[test]
    fn the_tunnels_argv_is_the_launchers_options_and_the_forward() {
        let argv = super::tunnel_args("acme-box", 4110);
        assert_eq!(
            argv,
            [
                "-T",
                "-o",
                "BatchMode=yes",
                "-o",
                "ServerAliveInterval=15",
                "-o",
                "ServerAliveCountMax=3",
                "-o",
                "ConnectTimeout=20",
                "-o",
                "StrictHostKeyChecking=accept-new",
                "-o",
                "ControlPath=none",
                "-o",
                "ExitOnForwardFailure=yes",
                "-L",
                "4110:127.0.0.1:4110",
                "--",
                "acme-box",
                "cat",
            ]
        );
    }

    /// A host that hangs after the connect ends with the limit, and `ssh` with it.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_call_that_outlasts_its_limit_is_unanswered() {
        use std::time::Duration;

        use testkit::proc::script;

        use super::call;
        use crate::host::HostError;

        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("hanging-ssh");
        script(&program, "#!/bin/sh\nexec sleep 30\n");
        let limit = Duration::from_millis(100);
        let error = call(&program, "acme-box", "true", None, limit)
            .await
            .unwrap_err();
        assert!(matches!(error, HostError::Unanswered(_)), "{error:?}");
    }
}
