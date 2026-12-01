//! One `command` call: a repository command (a check, an install) run in a worktree.
//!
//! Any program, no shell, in a clone of the last scan or a folder inside one, as `serve`'s; a
//! first word that is a path is the worktree's, a bare one is looked up on the command `PATH`
//! ([`command_env`]: the user's interactive `PATH` on a POSIX host, F10) to an absolute path
//! before the spawn, with each `PATHEXT` extension on Windows (F7), and the program runs with
//! that `PATH` (an `npm` is an `env node` script). A program found nowhere is an `exit` with no
//! code and the reason as its `stderr_tail`. It runs in its own process group through `exec`'s
//! spawn, stop and output reading: the timeout, a `cancel` and the helper's exit stop it as an
//! `exec`'s. Its `stdin`, when given, is written and the pipe closed (a command reviewer reads
//! its prompt to the end); else its stdin is empty. Its output, as its `output` says: `tail` (a
//! check's), stdout and stderr kept as one tail, interleaved as read, of which the last
//! [`TAIL_BYTES`] travel in the `exit` frame; `whole` (a command reviewer's answer), stdout
//! from its start up to `maxBytes` (at most 1 MiB; past it `truncated`) and stderr's last
//! [`TAIL_BYTES`] apart. [`on_path`] is also how the probe finds the command reviewers.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::process::Command;
use tokio::sync::oneshot;

use super::exec::{self, Head, Limits, Refusal, Sink, Started, Tail, as_path, inside_a_clone};
use super::probe;
use crate::host::protocol::{CommandCall, HelperErrorCode, HelperReply, OutputKeep};

/// The bytes of output the `exit` frame carries at most: the last ones.
pub(crate) const TAIL_BYTES: usize = 16 * 1024;

/// How long a command's output is read past its end and its group's kill: a daemon it started
/// out of its group (a build tool's) may hold the pipes for good.
const DRAIN: Duration = Duration::from_secs(1);

/// The extensions Windows tries when `PATHEXT` is not set.
#[cfg(windows)]
const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

/// How a `command` begins.
#[derive(Debug)]
pub(crate) enum Begun {
    /// The program runs.
    Started(Box<Started>),
    /// No program is there: why, as the `exit` frame's `stderr_tail`.
    NotFound(String),
}

/// What the helper reads once of the user's interactive shell (F10, D16): the `PATH` a command
/// is looked up on and runs with, and whether an API key is set there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CommandEnv {
    /// The command `PATH`: the interactive shell's on a POSIX host (`$SHELL`, else
    /// `/bin/sh`), else the helper's own.
    pub path: OsString,
    /// `path` is the interactive shell's; false when it is the helper's own (Windows, or a
    /// shell that gave none: it failed, hung or printed no value). The probe says it (issue #24).
    pub from_shell: bool,
    /// `ANTHROPIC_API_KEY` or `ANTHROPIC_AUTH_TOKEN` is set in the interactive shell.
    pub api_key: bool,
}

/// The [`CommandEnv`]: one interactive shell call; the helper's own `PATH` when the shell gave
/// none.
#[cfg(unix)]
pub(crate) async fn command_env() -> CommandEnv {
    let shell = super::login_env::shell();
    let found = super::shell_path::interactive(Path::new(&shell))
        .await
        .unwrap_or_default();
    let from_shell = found.path.is_some();
    CommandEnv {
        path: found
            .path
            .unwrap_or_else(|| std::env::var_os("PATH").unwrap_or_default()),
        from_shell,
        api_key: found.api_key,
    }
}

/// The helper's own environment: Windows has no interactive shell to ask; its own is the
/// user's.
#[cfg(not(unix))]
pub(crate) async fn command_env() -> CommandEnv {
    CommandEnv {
        path: std::env::var_os("PATH").unwrap_or_default(),
        from_shell: false,
        api_key: false,
    }
}

/// Starts `call` in its `cwd` (canonical, inside one of the real `clones`), its program found
/// on `path_var` (without the folders under `/mnt` when `in_wsl`).
///
/// # Errors
/// A [`Refusal`]: `refused` for an empty `argv`, a `cwd` outside the clones or a `whole`
/// output over [`OutputKeep::MAX_WHOLE_BYTES`], `io` for a spawn that failed for another
/// reason than a missing program.
pub(crate) fn start(
    call: &CommandCall,
    clones: &[PathBuf],
    path_var: &OsStr,
    in_wsl: bool,
) -> Result<Begun, Refusal> {
    let Some(program) = call.argv.first() else {
        return Err(Refusal::new(
            HelperErrorCode::Refused,
            "argv is empty".to_owned(),
        ));
    };
    if let OutputKeep::Whole { max_bytes } = call.output
        && max_bytes > OutputKeep::MAX_WHOLE_BYTES
    {
        return Err(Refusal::new(
            HelperErrorCode::Refused,
            format!("maxBytes {max_bytes} is over the 1 MiB a command may keep"),
        ));
    }
    let outside = || {
        Refusal::new(
            HelperErrorCode::Refused,
            format!("{} is not in a scanned clone", call.cwd.display()),
        )
    };
    let cwd = call.cwd.canonicalize().map_err(|_| outside())?;
    if !inside_a_clone(&cwd, clones) {
        return Err(outside());
    }
    let resolved = match program_of(program, &cwd, path_var, in_wsl) {
        Ok(resolved) => resolved,
        Err(reason) => return Ok(Begun::NotFound(reason)),
    };
    let mut command = Command::new(&resolved);
    command
        .args(call.argv.iter().skip(1))
        .current_dir(start_dir(&cwd))
        .env("PATH", child_path(path_var, in_wsl));
    // Over the helper's own environment and the `PATH` above, as an `exec`'s (R23).
    for name in &call.env_remove {
        command.env_remove(name);
    }
    command.envs(&call.env);
    let stdin = call.stdin.clone().map(String::into_bytes);
    match exec::spawn(command, stdin, false) {
        Ok(started) => Ok(Begun::Started(Box::new(started.draining_at_most(DRAIN)))),
        // Gone between the lookup and the spawn.
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Begun::NotFound(format!(
            "{program} not found at {}",
            resolved.display()
        ))),
        Err(error) => Err(Refusal::new(
            HelperErrorCode::Io,
            format!("the command did not start: {error}"),
        )),
    }
}

/// Where the bare name `name` is on the command `PATH` `path_var` (without the folders under
/// `/mnt` when `in_wsl`), as a `command` would find it (Windows: through `PATHEXT`); none when
/// it is not there. The probe's command reviewers.
pub(crate) fn on_path(name: &str, path_var: &OsStr, in_wsl: bool) -> Option<PathBuf> {
    if Path::new(name).components().count() != 1 {
        return None;
    }
    // A bare name: the folder it would be a path in is never read.
    resolve(name, Path::new("."), path_var, in_wsl, pathext().as_deref())
}

/// The program `program` names, for a spawn in `cwd` (canonical): a path is `cwd`'s, a bare
/// name is looked up on `path_var` (without the folders under `/mnt` when `in_wsl`, as the
/// probe's), each in its [`spellings`] (Windows: `PATHEXT`, F7). `command` and `serve` take
/// it, so a dev server finds nvm's `npm` as a check does (Ruling R22).
///
/// # Errors
/// Why there is none, in the words its frame carries: `<program> not found on this machine's
/// PATH`, `<program> not found in <cwd>`, or `<program> is not executable` for a file there
/// without the execute bit.
pub(crate) fn program_of(
    program: &str,
    cwd: &Path,
    path_var: &OsStr,
    in_wsl: bool,
) -> Result<PathBuf, String> {
    let pathext = pathext();
    if let Some(found) = resolve(program, cwd, path_var, in_wsl, pathext.as_deref()) {
        return Ok(found);
    }
    Err(match as_path(program, cwd) {
        Some(path)
            if spellings(&path, pathext.as_deref())
                .iter()
                .any(|candidate| candidate.is_file()) =>
        {
            format!("{program} is not executable")
        }
        Some(_) => format!("{program} not found in {}", cwd.display()),
        None => format!("{program} not found on this machine's PATH"),
    })
}

/// The `PATH` a command or a server runs with: the folders its program was looked up in
/// ([`probe::searched_folders`]: no empty or relative entry, none under `/mnt` when `in_wsl`),
/// so the lookup and the run see the same ones; `path_var` itself when they do not join.
pub(crate) fn child_path(path_var: &OsStr, in_wsl: bool) -> OsString {
    std::env::join_paths(probe::searched_folders(path_var, in_wsl))
        .unwrap_or_else(|_| path_var.to_owned())
}

/// The folder a command starts in: `cwd`, on Windows without the verbatim prefix
/// `canonicalize` gives a drive path (`\\?\C:\…`), which `cmd.exe` (that runs a `.cmd` check)
/// does not take as its current folder.
pub(crate) fn start_dir(cwd: &Path) -> PathBuf {
    #[cfg(windows)]
    if let Some(drive) = cwd.to_str().and_then(without_verbatim_drive) {
        return PathBuf::from(drive);
    }
    cwd.to_path_buf()
}

/// `text` without a leading `\\?\` when a drive path follows (`\\?\C:\r`), else none: a
/// verbatim UNC path (`\\?\UNC\…`) keeps its prefix.
#[cfg_attr(
    not(any(windows, test)),
    expect(dead_code, reason = "a Windows spawn only; tested on every OS")
)]
fn without_verbatim_drive(text: &str) -> Option<&str> {
    let rest = text.strip_prefix(r"\\?\")?;
    let mut chars = rest.chars();
    let drive = chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.next() == Some(':');
    drive.then_some(rest)
}

/// The `exit` frame of a command whose program was not found: no code, `reason` as its
/// `stderr_tail`, and an empty output of the kind `output` keeps.
#[must_use]
pub(crate) fn not_found_exit(id: String, reason: String, output: OutputKeep) -> HelperReply {
    let whole = !output.is_tail();
    HelperReply::Exit {
        id,
        code: None,
        signal: None,
        timed_out: false,
        stderr_tail: Some(reason),
        tail: (!whole).then(String::new),
        stdout: whole.then(String::new),
        truncated: false,
        path: None,
    }
}

/// Runs a started command to its end (or `limits.timeout`, or `stop`), as `exec` runs a call;
/// its `exit` frame, with its output as `output` keeps it.
pub(crate) async fn run(
    id: String,
    started: Started,
    limits: Limits,
    stop: oneshot::Receiver<()>,
    output: OutputKeep,
) -> HelperReply {
    match output {
        OutputKeep::Tail => {
            let tail = Arc::new(Mutex::new(Tail::new(TAIL_BYTES)));
            let reply = exec::run(id, started, limits, stop, Sink::Tail(Arc::clone(&tail))).await;
            with_output(reply, |frame| {
                if let HelperReply::Exit { tail: kept, .. } = frame {
                    *kept = Some(exec::lock(&tail).text());
                }
            })
        }
        OutputKeep::Whole { max_bytes } => {
            let stdout = Arc::new(Mutex::new(Head::new(
                usize::try_from(max_bytes).unwrap_or(usize::MAX),
            )));
            let stderr = Arc::new(Mutex::new(Tail::new(TAIL_BYTES)));
            let sink = Sink::Split {
                stdout: Arc::clone(&stdout),
                stderr: Arc::clone(&stderr),
            };
            let reply = exec::run(id, started, limits, stop, sink).await;
            with_output(reply, |frame| {
                if let HelperReply::Exit {
                    stderr_tail,
                    stdout: whole,
                    truncated,
                    ..
                } = frame
                {
                    let head = exec::lock(&stdout);
                    *whole = Some(head.text());
                    *truncated = head.truncated();
                    *stderr_tail = Some(exec::lock(&stderr).text());
                }
            })
        }
    }
}

/// `reply` with `add` applied when it is an `exit` frame; any other (an `io` error) as it is.
fn with_output(mut reply: HelperReply, add: impl FnOnce(&mut HelperReply)) -> HelperReply {
    if matches!(reply, HelperReply::Exit { .. }) {
        add(&mut reply);
    }
    reply
}

/// The first executable file `program` names: under `cwd` for a path, else in the folders of
/// `path_var` (without those under `/mnt` when `in_wsl`, as the probe's), each in its
/// [`spellings`].
fn resolve(
    program: &str,
    cwd: &Path,
    path_var: &OsStr,
    in_wsl: bool,
    pathext: Option<&OsStr>,
) -> Option<PathBuf> {
    let bases = match as_path(program, cwd) {
        Some(path) => vec![path],
        None => probe::searched_folders(path_var, in_wsl)
            .into_iter()
            .map(|folder| folder.join(program))
            .collect(),
    };
    bases
        .iter()
        .flat_map(|base| spellings(base, pathext))
        .find(|candidate| probe::is_executable(candidate))
}

/// `PATHEXT` on Windows (its default when unset); none on POSIX, which names programs whole.
#[cfg_attr(
    windows,
    expect(
        clippy::unnecessary_wraps,
        reason = "one signature for both OSes: none on POSIX"
    )
)]
fn pathext() -> Option<OsString> {
    #[cfg(windows)]
    {
        Some(
            std::env::var_os("PATHEXT")
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| DEFAULT_PATHEXT.into()),
        )
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The files a program at `base` may be: `base` itself on POSIX (`pathext` none); on Windows
/// (F7), `base` when its extension is one of `pathext`'s, else `base` with each of them, in
/// `pathext`'s order (`npm` is `npm.cmd`: the `npm` beside it is a `sh` script).
fn spellings(base: &Path, pathext: Option<&OsStr>) -> Vec<PathBuf> {
    let Some(pathext) = pathext else {
        return vec![base.to_path_buf()];
    };
    let pathext = pathext.to_string_lossy();
    let extensions: Vec<&str> = pathext
        .split(';')
        .map(str::trim)
        .filter_map(|extension| extension.strip_prefix('.'))
        .filter(|extension| !extension.is_empty())
        .collect();
    let has_one = base.extension().and_then(OsStr::to_str).is_some_and(|own| {
        extensions
            .iter()
            .any(|extension| extension.eq_ignore_ascii_case(own))
    });
    if has_one {
        return vec![base.to_path_buf()];
    }
    extensions
        .iter()
        .map(|extension| {
            let mut spelled = base.as_os_str().to_owned();
            spelled.push(".");
            spelled.push(extension);
            PathBuf::from(spelled)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};

    use super::spellings;

    const WINDOWS: &str = ".COM;.EXE;.BAT;.CMD";

    #[test]
    fn a_bare_name_on_windows_is_tried_with_each_pathext_extension() {
        let base = Path::new("/b/jtest");
        assert_eq!(
            spellings(base, Some(OsStr::new(WINDOWS))),
            [
                "/b/jtest.COM",
                "/b/jtest.EXE",
                "/b/jtest.BAT",
                "/b/jtest.CMD"
            ]
            .map(PathBuf::from)
        );
        assert_eq!(
            spellings(Path::new("/b/jtest.cmd"), Some(OsStr::new(WINDOWS))),
            [PathBuf::from("/b/jtest.cmd")]
        );
        assert_eq!(
            spellings(Path::new("/b/python3.11"), Some(OsStr::new(".EXE")))[0],
            PathBuf::from("/b/python3.11.EXE")
        );
        assert_eq!(spellings(base, None), [base.to_path_buf()]);
    }

    #[test]
    fn a_verbatim_drive_path_loses_its_prefix_and_a_unc_one_keeps_it() {
        use super::without_verbatim_drive;
        assert_eq!(
            without_verbatim_drive(r"\\?\C:\r\acme-demo"),
            Some(r"C:\r\acme-demo")
        );
        assert_eq!(without_verbatim_drive(r"\\?\UNC\server\share"), None);
        assert_eq!(without_verbatim_drive(r"C:\r"), None);
        assert_eq!(without_verbatim_drive("/r/acme-demo"), None);
    }

    #[cfg(unix)]
    mod posix {
        use std::collections::BTreeMap;
        use std::ffi::OsString;
        use std::fs;
        use std::path::{Path, PathBuf};
        use std::time::{Duration, Instant};

        use testkit::proc::{gone, script};
        use tokio::sync::oneshot;

        use super::super::{Begun, TAIL_BYTES, not_found_exit, on_path, run, start};
        use crate::helper::exec::Limits;
        use crate::host::protocol::{CommandCall, HelperErrorCode, HelperReply, OutputKeep};

        /// A clone with a worktree, and a `bin` folder that is the command `PATH`'s only one.
        struct Site {
            dir: tempfile::TempDir,
        }

        impl Site {
            fn new() -> Self {
                let dir = tempfile::tempdir().unwrap();
                fs::create_dir_all(dir.path().join("bin")).unwrap();
                fs::create_dir_all(dir.path().join("repos/acme-demo/.claude/worktrees/gh-1"))
                    .unwrap();
                fs::create_dir_all(dir.path().join("repos/acme-demo2")).unwrap();
                Self { dir }
            }

            fn path(&self, rest: &str) -> PathBuf {
                self.dir.path().join(rest).canonicalize().unwrap()
            }

            fn clones(&self) -> Vec<PathBuf> {
                vec![self.path("repos/acme-demo")]
            }

            fn worktree(&self) -> PathBuf {
                self.path("repos/acme-demo/.claude/worktrees/gh-1")
            }

            /// The command `PATH`: the `bin` folder, then the system's for the scripts' `sh`.
            fn path_var(&self) -> OsString {
                std::env::join_paths([self.path("bin"), "/usr/bin".into(), "/bin".into()]).unwrap()
            }

            fn tool(&self, name: &str, body: &str) -> PathBuf {
                let path = self.dir.path().join("bin").join(name);
                script(&path, &format!("#!/bin/sh\n{body}\n"));
                path
            }
        }

        fn put(path: &Path, body: &str) {
            script(path, &format!("#!/bin/sh\n{body}\n"));
        }

        fn call(argv: &[&str], cwd: &Path, timeout_ms: u64) -> CommandCall {
            CommandCall {
                argv: argv.iter().map(|arg| (*arg).to_owned()).collect(),
                cwd: cwd.to_path_buf(),
                timeout_ms,
                env: BTreeMap::new(),
                env_remove: Vec::new(),
                stdin: None,
                output: OutputKeep::Tail,
            }
        }

        /// Starts and runs `call` to its end; its `exit` frame.
        async fn ran(site: &Site, call: &CommandCall) -> HelperReply {
            let begun = start(call, &site.clones(), &site.path_var(), false).unwrap();
            let Begun::Started(started) = begun else {
                panic!("not started: {begun:?}");
            };
            let (_stop, stopped) = oneshot::channel();
            let limits = Limits {
                timeout: Duration::from_millis(call.timeout_ms),
                grace: Duration::from_millis(200),
            };
            run("k".to_owned(), *started, limits, stopped, call.output).await
        }

        fn tail_of(reply: &HelperReply) -> &str {
            let HelperReply::Exit {
                tail: Some(tail), ..
            } = reply
            else {
                panic!("no tail: {reply:?}");
            };
            tail
        }

        /// The program is found on the command `PATH`, runs in the worktree with that `PATH` (it
        /// calls a sibling by its bare name, as `npm` calls `node`), and its code and both streams
        /// come back.
        #[tokio::test]
        async fn a_command_runs_in_the_worktree_and_returns_its_code_and_tail() {
            let site = Site::new();
            site.tool("sibling", "echo 'from the sibling'");
            site.tool("check", "pwd -P\necho 'to stderr' >&2\nsibling\nexit 3");
            let reply = ran(&site, &call(&["check", "--all"], &site.worktree(), 10_000)).await;
            let HelperReply::Exit {
                code,
                timed_out,
                stderr_tail,
                ..
            } = &reply
            else {
                panic!("{reply:?}");
            };
            assert_eq!((*code, *timed_out, stderr_tail), (Some(3), false, &None));
            // Two pipes, read on two tasks: each line is there, in no promised order.
            let tail = tail_of(&reply);
            let lines: Vec<&str> = tail.lines().collect();
            let worktree = site.worktree().display().to_string();
            for line in [worktree.as_str(), "to stderr", "from the sibling"] {
                assert!(lines.contains(&line), "{line:?} in {tail:?}");
            }
            assert_eq!(lines.len(), 3, "{tail:?}");
            // A path is the worktree's.
            put(&site.worktree().join("gradlew"), "echo \"gradle $1\"");
            let reply = ran(
                &site,
                &call(&["./gradlew", "test"], &site.worktree(), 10_000),
            )
            .await;
            assert_eq!(tail_of(&reply), "gradle test\n");
        }

        #[test]
        fn a_command_outside_a_clone_is_refused() {
            let site = Site::new();
            site.tool("check", "exit 0");
            for cwd in [
                site.path("repos/acme-demo2"),
                site.path("repos"),
                site.dir.path().join("missing"),
                // A link inside the clone to a folder outside it: its real path is outside.
                {
                    let link = site.path("repos/acme-demo").join("out");
                    std::os::unix::fs::symlink(site.path("repos/acme-demo2"), &link).unwrap();
                    link
                },
            ] {
                let refusal = start(
                    &call(&["check"], &cwd, 1000),
                    &site.clones(),
                    &site.path_var(),
                    false,
                )
                .unwrap_err();
                assert_eq!(refusal.code, HelperErrorCode::Refused, "{cwd:?}");
            }
            let empty = start(
                &call(&[], &site.worktree(), 1000),
                &site.clones(),
                &site.path_var(),
                false,
            )
            .unwrap_err();
            assert_eq!(empty.code, HelperErrorCode::Refused);
        }

        #[test]
        fn a_program_not_on_path_says_so() {
            let site = Site::new();
            let not_found = |argv: &[&str]| match start(
                &call(argv, &site.worktree(), 1000),
                &site.clones(),
                &site.path_var(),
                false,
            )
            .unwrap()
            {
                Begun::NotFound(reason) => reason,
                Begun::Started(_) => panic!("{argv:?} started"),
            };
            assert_eq!(
                not_found(&["pnpm", "test"]),
                "pnpm not found on this machine's PATH"
            );
            assert_eq!(
                not_found(&["./gradlew"]),
                format!("./gradlew not found in {}", site.worktree().display())
            );
            let HelperReply::Exit {
                id,
                code,
                signal,
                timed_out,
                stderr_tail,
                tail,
                stdout,
                truncated,
                path: _,
            } = not_found_exit(
                "k".to_owned(),
                "pnpm not found on this machine's PATH".to_owned(),
                OutputKeep::Tail,
            )
            else {
                panic!("not an exit");
            };
            assert_eq!(
                (id.as_str(), code, signal, timed_out, truncated),
                ("k", None, None, false, false)
            );
            assert_eq!(
                stderr_tail.as_deref(),
                Some("pnpm not found on this machine's PATH")
            );
            assert_eq!((tail.as_deref(), stdout), (Some(""), None));
            let HelperReply::Exit { tail, stdout, .. } = not_found_exit(
                "k".to_owned(),
                "codex not found on this machine's PATH".to_owned(),
                OutputKeep::Whole { max_bytes: 10 },
            ) else {
                panic!("not an exit");
            };
            assert_eq!((tail, stdout.as_deref()), (None, Some("")));
        }

        /// The probe's command reviewers: a bare name on the command `PATH`, never a path.
        #[test]
        fn on_path_finds_a_bare_name_only() {
            let site = Site::new();
            let codex = site.tool("codex", "exit 0");
            assert_eq!(on_path("codex", &site.path_var(), false), Some(codex));
            assert_eq!(on_path("gemini", &site.path_var(), false), None);
            let absolute = site.path("bin/codex");
            assert_eq!(
                on_path(absolute.to_str().unwrap(), &site.path_var(), false),
                None
            );
            assert_eq!(on_path("bin/codex", &site.path_var(), false), None);
        }

        /// R23: the call's `env` is set and its `envRemove` unset, over the helper's own
        /// environment (a check runs under the agent's push lock and `gh` sign-out).
        #[tokio::test]
        async fn a_command_runs_with_its_env_and_without_env_remove() {
            let site = Site::new();
            site.tool(
                "env-check",
                "echo \"A=${JARVIS_A-unset} HOME=${HOME-unset}\"",
            );
            let mut with_env = call(&["env-check"], &site.worktree(), 10_000);
            with_env.env = BTreeMap::from([("JARVIS_A".to_owned(), "set".to_owned())]);
            with_env.env_remove = vec!["HOME".to_owned()];
            let reply = ran(&site, &with_env).await;
            assert_eq!(tail_of(&reply), "A=set HOME=unset\n");
        }

        /// The child runs on the folders its program was looked up in: no empty or relative
        /// entry, none under `/mnt` in WSL.
        #[tokio::test]
        async fn the_child_path_is_the_searched_folders() {
            let site = Site::new();
            site.tool("show-path", "printf '%s' \"$PATH\"");
            let bin = site.path("bin");
            let path_var = format!(":relative:{}:/mnt/c/Windows:/usr/bin:/bin", bin.display());
            let begun = start(
                &call(&["show-path"], &site.worktree(), 10_000),
                &site.clones(),
                path_var.as_ref(),
                true,
            )
            .unwrap();
            let Begun::Started(started) = begun else {
                panic!("not started: {begun:?}");
            };
            let (_stop, stopped) = oneshot::channel();
            let limits = Limits {
                timeout: Duration::from_secs(10),
                grace: Duration::from_millis(200),
            };
            let reply = run("k".to_owned(), *started, limits, stopped, OutputKeep::Tail).await;
            assert_eq!(tail_of(&reply), format!("{}:/usr/bin:/bin", bin.display()));
        }

        #[test]
        fn a_path_that_is_a_file_without_the_execute_bit_is_not_executable() {
            let site = Site::new();
            fs::write(site.worktree().join("check.sh"), "echo hi\n").unwrap();
            let begun = start(
                &call(&["./check.sh"], &site.worktree(), 1000),
                &site.clones(),
                &site.path_var(),
                false,
            )
            .unwrap();
            let Begun::NotFound(reason) = begun else {
                panic!("started");
            };
            assert_eq!(reason, "./check.sh is not executable");
        }

        /// A child the command left waiting holds the pipes: the group's kill takes it too.
        #[tokio::test]
        async fn a_timeout_kills_the_group_and_says_timed_out() {
            let site = Site::new();
            let pid = site.dir.path().join("sleep.pid");
            site.tool(
                "hang",
                &format!(
                    "sleep 600 &\necho $! > '{}'\necho started\nwait",
                    pid.display()
                ),
            );
            let started = Instant::now();
            let reply = ran(&site, &call(&["hang"], &site.worktree(), 500)).await;
            assert!(started.elapsed() < Duration::from_secs(5), "bounded");
            let HelperReply::Exit {
                code, timed_out, ..
            } = &reply
            else {
                panic!("{reply:?}");
            };
            assert_eq!((*code, *timed_out), (None, true));
            assert_eq!(tail_of(&reply), "started\n");
            let pid = std::fs::read_to_string(pid).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !gone(pid.trim()) {
                assert!(Instant::now() < deadline, "the command's child is alive");
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        #[tokio::test]
        async fn only_the_last_16_kib_travels() {
            let site = Site::new();
            site.tool("loud", "head -c 200000 /dev/zero | tr '\\0' a\nprintf end");
            let reply = ran(&site, &call(&["loud"], &site.worktree(), 10_000)).await;
            let tail = tail_of(&reply);
            assert_eq!(tail.len(), TAIL_BYTES);
            assert!(tail.ends_with("aaaend"), "{}", &tail[tail.len() - 20..]);
        }
    }
}

/// F7: Windows starts a `.cmd` only by its full name; the bare name is found through
/// `PATHEXT`. Runs in the `windows` CI job: no Rust build for Windows links on the dev machine.
#[cfg(all(test, windows))]
mod windows_tests {
    use std::fs;

    use tokio::sync::oneshot;

    use super::{Begun, run, start};
    use crate::helper::exec::Limits;
    use crate::host::protocol::{CommandCall, HelperReply};

    #[tokio::test]
    async fn a_cmd_file_is_found_through_pathext() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        let clone = dir.path().join("acme-demo");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&clone).unwrap();
        fs::write(
            bin.join("jtest.cmd"),
            "@echo off\r\necho ran %1\r\nexit /b 3\r\n",
        )
        .unwrap();
        let clone = clone.canonicalize().unwrap();
        let call = CommandCall {
            argv: vec!["jtest".to_owned(), "arg".to_owned()],
            cwd: clone.clone(),
            timeout_ms: 30_000,
            env: std::collections::BTreeMap::new(),
            env_remove: Vec::new(),
            stdin: None,
            output: crate::host::protocol::OutputKeep::Tail,
        };
        let begun = start(&call, &[clone], bin.as_os_str(), false).unwrap();
        let Begun::Started(started) = begun else {
            panic!("not started: {begun:?}");
        };
        let (_stop, stopped) = oneshot::channel();
        let limits = Limits {
            timeout: std::time::Duration::from_secs(30),
            grace: std::time::Duration::from_secs(1),
        };
        let reply = run("k".to_owned(), *started, limits, stopped, call.output).await;
        let HelperReply::Exit { code, tail, .. } = reply else {
            panic!("{reply:?}");
        };
        assert_eq!(code, Some(3));
        let tail = tail.unwrap_or_default();
        assert!(tail.contains("ran arg"), "{tail:?}");
    }
}
