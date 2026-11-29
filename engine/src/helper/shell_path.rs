//! The user's interactive `PATH` (F10): what a repository command is looked up on and runs with.
//!
//! A bare `PATH` lacks what a version manager adds (nvm's `node`, `npm`), and so does a login
//! shell's: only an interactive one reads the `.bashrc` that adds it. So the helper asks
//! `$SHELL -ilc` (else `/bin/sh`) once, at `hello`, through `login_env::shell_output` (a session
//! of its own, an empty stdin, a 10 s limit that kills its group). A `.bashrc` prints before the
//! script runs, so the value is the text between two markers. The same call says whether an
//! API key is set in that shell (user-flow P5, D16): a flag, never the key.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;
use std::time::Duration;

use super::login_env::shell_output;

/// How long the interactive shell may take before commands run on the helper's own `PATH`.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(10);

/// What leads the value in the shell's output.
const START: &str = "__JARVIS_PATH__";

/// What leads the API key's flag (D16): `1` or `11` when a key is set, nothing when none is.
const KEY: &str = "__JARVIS_KEY__";

/// What ends each value.
const END: &str = "__JARVIS_END__";

/// The one script the shell runs: fixed, with no value from the host or from settings in it.
/// It prints the `PATH`, and for the API key (user-flow P5, D16) only a `1` per variable set,
/// never its value.
const SCRIPT: &str = r#"printf "\n__JARVIS_PATH__%s__JARVIS_END__\n__JARVIS_KEY__%s__JARVIS_END__\n" "$PATH" "${ANTHROPIC_API_KEY:+1}${ANTHROPIC_AUTH_TOKEN:+1}""#;

/// What the interactive shell says: its `PATH`, when it printed one, and whether an API key is
/// set there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Interactive {
    /// Its `PATH`; none when it printed no value between the markers.
    pub path: Option<OsString>,
    /// `ANTHROPIC_API_KEY` or `ANTHROPIC_AUTH_TOKEN` is set in it (D16).
    pub api_key: bool,
}

/// What `shell`, run as an interactive login shell, says, at most [`TIMEOUT`]; none when it
/// could not run, exited other than 0 or ran too long.
pub(crate) async fn interactive(shell: &Path) -> Option<Interactive> {
    read(shell, TIMEOUT).await
}

/// [`interactive`] with a time limit of `timeout`.
async fn read(shell: &Path, timeout: Duration) -> Option<Interactive> {
    match shell_output(shell.as_os_str(), "-ilc", SCRIPT, timeout).await {
        Ok(output) => {
            let path = between(&output, START).map(|value| OsStr::from_bytes(value).to_owned());
            if path.is_none() {
                tracing::debug!(shell = %shell.display(), "the interactive shell printed no PATH");
            }
            Some(Interactive {
                path,
                api_key: between(&output, KEY).is_some(),
            })
        }
        Err(reason) => {
            tracing::debug!(shell = %shell.display(), reason, "no interactive PATH");
            None
        }
    }
}

/// The text between the last `start` and the [`END`] after it (a shell that echoes the command
/// it was given prints the markers too, before the value); none when either is missing or
/// nothing is between them.
fn between<'a>(output: &'a [u8], start: &str) -> Option<&'a [u8]> {
    let start = start.as_bytes();
    let end = END.as_bytes();
    let at = output
        .windows(start.len())
        .rposition(|window| window == start)?
        + start.len();
    let rest = &output[at..];
    let length = rest.windows(end.len()).position(|window| window == end)?;
    let value = &rest[..length];
    (!value.is_empty()).then_some(value)
}

/// The `PATH` between [`START`] and [`END`] ([`between`]).
#[cfg(test)]
fn between_markers(output: &[u8]) -> Option<OsString> {
    between(output, START).map(|value| OsStr::from_bytes(value).to_owned())
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use testkit::proc::{gone, script};

    use super::{SCRIPT, between_markers, read};

    /// A shell at `<dir>/shell`: `body`, called as `$SHELL -ilc <script>`.
    fn shell_in(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("shell");
        script(&path, &format!("#!/bin/sh\n{body}\n"));
        path
    }

    /// Runs the given script as a real shell would, with no `.bashrc`.
    const RUN: &str = r#"exec /bin/sh -c "$2""#;

    #[test]
    fn the_script_prints_the_markers_around_the_path_and_the_keys_flag_only() {
        assert_eq!(
            SCRIPT,
            r#"printf "\n__JARVIS_PATH__%s__JARVIS_END__\n__JARVIS_KEY__%s__JARVIS_END__\n" "$PATH" "${ANTHROPIC_API_KEY:+1}${ANTHROPIC_AUTH_TOKEN:+1}""#
        );
    }

    /// D16: a key set in the interactive shell is a flag, never its value.
    #[tokio::test]
    async fn an_api_key_in_the_interactive_shell_is_a_flag() {
        let dir = tempfile::tempdir().unwrap();
        let shell = shell_in(
            dir.path(),
            &format!("ANTHROPIC_API_KEY=sk-ant-FAKE0123456789\nexport ANTHROPIC_API_KEY\n{RUN}"),
        );
        let found = read(&shell, Duration::from_secs(5)).await.unwrap();
        assert!(found.api_key);
        let plain = shell_in(
            dir.path(),
            &format!("unset ANTHROPIC_API_KEY ANTHROPIC_AUTH_TOKEN\n{RUN}"),
        );
        assert!(!read(&plain, Duration::from_secs(5)).await.unwrap().api_key);
    }

    #[test]
    fn the_value_is_the_text_between_the_last_start_and_its_end() {
        let echoed = format!("running: {SCRIPT}\n");
        let output =
            format!("welcome\n{echoed}\n__JARVIS_PATH__/nvm/bin:/usr/bin__JARVIS_END__\nbye");
        assert_eq!(
            between_markers(output.as_bytes()),
            Some(OsString::from("/nvm/bin:/usr/bin"))
        );
        assert_eq!(between_markers(b"__JARVIS_PATH____JARVIS_END__\n"), None);
        assert_eq!(between_markers(b"__JARVIS_PATH__/usr/bin"), None);
        assert_eq!(between_markers(b"/usr/bin__JARVIS_END__"), None);
        assert_eq!(between_markers(b""), None);
    }

    /// F10: a `.bashrc` prints first; nvm's folder is on the interactive `PATH` only.
    #[tokio::test]
    async fn the_interactive_path_is_read_between_the_markers() {
        let dir = tempfile::tempdir().unwrap();
        let args = dir.path().join("args");
        let shell = shell_in(
            dir.path(),
            &format!(
                "printf '%s\\n' \"$1\" > '{}'\necho 'welcome to the bashrc'\nprintf 'no newline'\nPATH=/home/u/.nvm/versions/node/v24/bin:/usr/bin:/bin\nexport PATH\n{RUN}",
                args.display()
            ),
        );
        assert_eq!(
            read(&shell, Duration::from_secs(5))
                .await
                .and_then(|found| found.path),
            Some(OsString::from(
                "/home/u/.nvm/versions/node/v24/bin:/usr/bin:/bin"
            ))
        );
        assert_eq!(std::fs::read_to_string(args).unwrap(), "-ilc\n");
    }

    /// A `.bashrc` that waits on a child: the read gives up at its limit and kills the group.
    #[tokio::test]
    async fn a_shell_that_hangs_gives_no_path() {
        let dir = tempfile::tempdir().unwrap();
        let pid = dir.path().join("pid");
        let shell = shell_in(
            dir.path(),
            &format!("sleep 60 &\necho $! > '{}'\nwait", pid.display()),
        );
        let started = Instant::now();
        assert_eq!(read(&shell, Duration::from_millis(500)).await, None);
        assert!(started.elapsed() < Duration::from_secs(5), "bounded");
        let pid = std::fs::read_to_string(pid).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !gone(pid.trim()) {
            assert!(Instant::now() < deadline, "the .bashrc's child is alive");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[tokio::test]
    async fn a_shell_that_prints_nothing_between_the_markers_gives_no_path() {
        let dir = tempfile::tempdir().unwrap();
        let empty = shell_in(dir.path(), &format!("PATH=\n{RUN}"));
        let path = |found: Option<super::Interactive>| found.and_then(|found| found.path);
        assert_eq!(path(read(&empty, Duration::from_secs(5)).await), None);
        let silent = shell_in(dir.path(), "echo 'no script run'");
        assert_eq!(path(read(&silent, Duration::from_secs(5)).await), None);
        assert_eq!(
            read(Path::new("/nonexistent/shell"), Duration::from_secs(5)).await,
            None
        );
    }
}
