//! The login environment (`jarvis-engine host --login-env`, spec §4.2): what a login shell on the
//! host exports, for a helper `ssh` started with a shell's bare environment, or `wsl.exe --exec`
//! with none (issue #24). The local helper does without: it has the session's environment, and
//! the interactive read (`shell_path`, `$SHELL -ilc`) reads the login files too.
//!
//! The helper takes it before anything else runs, so its own `PATH` is the login shell's. The
//! probe's `PATH`, which a rating's and a Worker's `PATH` are built from, is the command `PATH`
//! (the interactive shell's, issue #24), which falls back to this one when that shell gives none.
//!
//! The read starts no thread, which is what lets `main` call `set_var` after it: a pipe held by a
//! daemon a profile started never ends, so a reader thread could be neither joined nor left
//! behind, and std cannot read a pipe with a limit on one thread. So [`read`] runs on a
//! current-thread runtime of its own, gone when it returns; `tests/login_env.rs` counts the threads.
//!
//! [`shell_output`] is how both shell reads run (this one and `shell_path`'s interactive `PATH`):
//! a session of its own, an empty stdin, a limited read and a time limit that kills its group.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt as _;
use std::pin::pin;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt as _;
use tokio::process::Command;

use super::exec::{self, Group, KillOnDrop};
use crate::host::protocol::LOGIN_ENV_WARNING;

/// How long the login shell may take before the helper goes on with its plain environment.
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// The shell when `$SHELL` says none: a POSIX login shell any host has.
const DEFAULT_SHELL: &str = "/bin/sh";

/// What leads the environment in the shell's output, so a profile's own printing is left out:
/// letters only, as the script passes it to `printf` as its format.
const MARKER: &str = "JARVIS_LOGIN_ENV_5f2c9e41";

/// The one script the shell runs: fixed, with no value from the host or from settings in it.
const SCRIPT: &str = "printf JARVIS_LOGIN_ENV_5f2c9e41; env -0";

/// The most of the shell's output read. A profile that prints forever fills the pipe past it and
/// so runs into the limit.
const MAX_OUTPUT: u64 = 16 * 1024 * 1024;

/// How long the output is read past the shell's end: what it wrote is in the pipe by then, and
/// only a daemon it left holding the pipe keeps the read from ending at once.
const AFTER_THE_END: Duration = Duration::from_millis(250);

/// How long a killed shell is waited for.
const KILLED_WAIT: Duration = Duration::from_secs(1);

/// The host's login shell: `$SHELL`, else [`DEFAULT_SHELL`].
#[must_use]
pub fn shell() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|shell| !shell.is_empty())
        .unwrap_or_else(|| DEFAULT_SHELL.to_owned())
}

/// Runs `shell` as a login shell, at most `timeout`; the environment it exports. None when it
/// could not run, exited other than 0, ran too long or printed none, each logged as a warning, the
/// host's log (spec §4.2). Its output is never logged: it holds the host's secrets.
#[must_use]
pub fn read(shell: &str, timeout: Duration) -> Option<Vec<(OsString, OsString)>> {
    let read = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(|error| format!("no runtime: {error}"))
        .and_then(|runtime| {
            runtime.block_on(shell_output(OsStr::new(shell), "-lc", SCRIPT, timeout))
        })
        .and_then(|output| parse(&output).ok_or_else(|| "it printed no environment".to_owned()));
    match read {
        Ok(vars) => Some(vars),
        Err(reason) => {
            tracing::warn!(shell, reason, "{LOGIN_ENV_WARNING}");
            None
        }
    }
}

/// What `shell <flags> <script>` writes on stdout, once it exited 0; else why not. Its stdin is
/// empty, so it never reads a frame, and its stderr goes nowhere: a daemon it left holding the
/// helper's would hold the `ssh` session open. It runs in a session of its own, with no
/// controlling terminal: an interactive shell (`-i`) in a group that is not the terminal's
/// foreground stops itself until it is (SIGTTIN), which a helper started from a terminal saw.
pub(super) async fn shell_output(
    shell: &OsStr,
    flags: &str,
    script: &str,
    timeout: Duration,
) -> Result<Vec<u8>, String> {
    let mut command = Command::new(shell);
    command
        .args([flags, script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    exec::new_session(&mut command);
    let mut child = command
        .spawn()
        .map_err(|error| format!("it did not run: {error}"))?;
    // Dropped midway (the helper's exit during the interactive read), the read takes the group
    // with it; released once the shell ended, so a daemon it left running is no concern of ours.
    let group =
        KillOnDrop::new(Group::of(&child).map_err(|error| format!("it did not run: {error}"))?);
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "it has no stdout".to_owned())?;
    let mut limited = stdout.take(MAX_OUTPUT);
    let mut output = Vec::new();
    let ended = {
        let mut reading = pin!(limited.read_to_end(&mut output));
        tokio::time::timeout(timeout, async {
            tokio::select! {
                status = child.wait() => {
                    // A read still going at the limit is a daemon's pipe: what is read stands.
                    let _ = tokio::time::timeout(AFTER_THE_END, &mut reading).await;
                    status
                }
                _ = &mut reading => child.wait().await,
            }
        })
        .await
    };
    let Ok(ended) = ended else {
        // The group, as a profile's child would go on otherwise. A daemon of its own session
        // is out of its reach, and is no worry: nothing here waits on it.
        drop(group);
        let _ = tokio::time::timeout(KILLED_WAIT, child.wait()).await;
        return Err(format!("it ran past {} s", timeout.as_secs_f32()));
    };
    group.release();
    match ended {
        Ok(status) if status.success() => Ok(output),
        Ok(status) => Err(format!("it exited with {status}")),
        Err(error) => Err(format!("it could not be waited for: {error}")),
    }
}

/// The entries of `env -0` in `output`: what follows the last marker (a profile that echoes the
/// command it was given prints the marker too), each ended by a NUL, so what a `.bash_logout`
/// prints after the last is none. An entry with no name is skipped. None without a marker or an
/// entry. No name is empty or holds `=`, and nothing holds a NUL, so `set_var` takes each.
fn parse(output: &[u8]) -> Option<Vec<(OsString, OsString)>> {
    let marker = MARKER.as_bytes();
    let at = output
        .windows(marker.len())
        .rposition(|window| window == marker)?;
    let (_, entries) = output.split_at(at + marker.len());
    let mut entries: Vec<&[u8]> = entries.split(|byte| *byte == 0).collect();
    entries.pop();
    let vars: Vec<_> = entries.into_iter().filter_map(entry).collect();
    (!vars.is_empty()).then_some(vars)
}

fn entry(entry: &[u8]) -> Option<(OsString, OsString)> {
    let equals = entry
        .iter()
        .position(|byte| *byte == b'=')
        .filter(|at| *at > 0)?;
    let (name, value) = entry.split_at(equals);
    let value = value.strip_prefix(b"=")?;
    Some((
        OsStr::from_bytes(name).to_owned(),
        OsStr::from_bytes(value).to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::Path;
    use std::time::{Duration, Instant};

    use testkit::proc::{gone, script};

    use super::{MARKER, SCRIPT, parse, read};

    fn var(key: &str, value: &str) -> (OsString, OsString) {
        (key.into(), value.into())
    }

    fn output_of(before: &str, entries: &str) -> Vec<u8> {
        format!("{before}{MARKER}{entries}").into_bytes()
    }

    #[test]
    fn the_script_prints_the_marker_as_it_is() {
        assert_eq!(SCRIPT, format!("printf {MARKER}; env -0"));
        assert!(
            MARKER
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "no character a shell or printf reads"
        );
    }

    #[test]
    fn a_value_with_a_newline_is_kept() {
        assert_eq!(
            parse(&output_of("", "A=one\ntwo\0B=three\0")),
            Some(vec![var("A", "one\ntwo"), var("B", "three")])
        );
    }

    #[test]
    fn a_value_with_an_equals_sign_splits_at_the_first() {
        assert_eq!(
            parse(&output_of("", "A=b=c\0")),
            Some(vec![var("A", "b=c")])
        );
    }

    #[test]
    fn what_a_profile_printed_before_the_marker_is_left_out() {
        assert_eq!(
            parse(&output_of("welcome\nA=not-this\0no newline: ", "A=b\0")),
            Some(vec![var("A", "b")])
        );
    }

    /// A profile that echoes the command it was given prints the marker too.
    #[test]
    fn the_last_marker_is_the_one_that_leads_the_environment() {
        let echoed = format!("running: {SCRIPT}\n");
        assert_eq!(
            parse(&output_of(&echoed, "A=b\0")),
            Some(vec![var("A", "b")])
        );
    }

    /// A login shell's `.bash_logout` prints after `env -0`.
    #[test]
    fn what_follows_the_last_nul_is_no_entry() {
        assert_eq!(
            parse(&output_of("", "A=b\0bye=now")),
            Some(vec![var("A", "b")])
        );
    }

    #[test]
    fn an_entry_with_no_name_is_skipped() {
        assert_eq!(
            parse(&output_of("", "=C:=x\0nothing\0A=b\0")),
            Some(vec![var("A", "b")])
        );
    }

    #[test]
    fn a_value_that_is_not_utf_8_is_kept() {
        use std::os::unix::ffi::OsStringExt as _;
        let mut output = output_of("", "A=");
        output.extend([0xFF, 0]);
        assert_eq!(
            parse(&output),
            Some(vec![("A".into(), OsString::from_vec(vec![0xFF]))])
        );
    }

    #[test]
    fn output_with_no_marker_or_no_entry_gives_none() {
        assert_eq!(parse(b"A=b\0"), None);
        assert_eq!(parse(&output_of("", "")), None);
    }

    /// A shell at `<dir>/shell`: `body`, called as `$SHELL -lc <script>`.
    fn shell_in(dir: &Path, body: &str) -> String {
        let path = dir.join("shell");
        script(&path, &format!("#!/bin/sh\n{body}\n"));
        path.to_str().unwrap().to_owned()
    }

    /// Runs the given script as a real shell would, with no profile.
    const RUN: &str = r#"exec /bin/sh -c "$2""#;

    #[test]
    fn a_shell_s_exports_are_read_and_a_profile_that_prints_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let shell = shell_in(
            dir.path(),
            &format!("printf 'welcome, no newline'\nexport LOGIN_ONLY='a\nb'\n{RUN}"),
        );
        let vars = read(&shell, Duration::from_secs(5)).unwrap();
        assert!(vars.contains(&var("LOGIN_ONLY", "a\nb")), "{vars:?}");
    }

    #[test]
    fn a_shell_that_is_given_the_lc_form_runs_it() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("args");
        let shell = shell_in(
            dir.path(),
            &format!("printf '%s\\n' \"$1\" \"$2\" > '{}'\n{RUN}", log.display()),
        );
        read(&shell, Duration::from_secs(5)).unwrap();
        assert_eq!(
            std::fs::read_to_string(log).unwrap(),
            format!("-lc\n{SCRIPT}\n")
        );
    }

    #[test]
    fn a_shell_that_exits_1_gives_none() {
        let dir = tempfile::tempdir().unwrap();
        let failing = shell_in(dir.path(), "/bin/sh -c \"$2\"\nexit 1");
        assert_eq!(read(&failing, Duration::from_secs(5)), None);
    }

    #[test]
    fn a_shell_that_does_not_run_gives_none() {
        assert_eq!(read("/nonexistent/shell", Duration::from_secs(5)), None);
    }

    /// A profile's own child holds the pipe, so killing the shell alone would leave it running.
    #[test]
    fn a_shell_that_outlasts_the_limit_gives_none_and_its_group_is_killed() {
        let dir = tempfile::tempdir().unwrap();
        let pid = dir.path().join("pid");
        let shell = shell_in(
            dir.path(),
            &format!("sleep 60 &\necho $! > '{}'\nwait", pid.display()),
        );
        let started = Instant::now();
        assert_eq!(read(&shell, Duration::from_millis(500)), None);
        assert!(started.elapsed() < Duration::from_secs(5), "bounded");
        let pid = std::fs::read_to_string(pid).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !gone(pid.trim()) {
            assert!(Instant::now() < deadline, "the profile's child is alive");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// A daemon a profile starts keeps the shell's stdout open past the shell's exit.
    #[test]
    fn a_child_that_holds_the_pipe_past_the_shell_s_end_does_not_hold_the_read() {
        let dir = tempfile::tempdir().unwrap();
        let pid = dir.path().join("pid");
        let shell = shell_in(
            dir.path(),
            &format!(
                "sleep 30 &\necho $! > '{}'\nexport LOGIN_ONLY=yes\n/bin/sh -c \"$2\"",
                pid.display()
            ),
        );
        let started = Instant::now();
        let vars = read(&shell, Duration::from_secs(10)).unwrap();
        assert!(vars.contains(&var("LOGIN_ONLY", "yes")), "{vars:?}");
        assert!(started.elapsed() < Duration::from_secs(5), "not until EOF");
        let pid = std::fs::read_to_string(pid).unwrap();
        assert!(!gone(pid.trim()), "it read to the end: nothing is killed");
        let _ = std::process::Command::new("kill")
            .args(["-KILL", pid.trim()])
            .status();
    }

    #[test]
    fn a_shell_that_reads_stdin_finds_it_empty() {
        let dir = tempfile::tempdir().unwrap();
        let shell = shell_in(dir.path(), &format!("cat >/dev/null\n{RUN}"));
        assert!(read(&shell, Duration::from_secs(5)).is_some());
    }
}
