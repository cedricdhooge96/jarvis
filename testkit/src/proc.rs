//! The processes a test starts or looks at: a stub script, whether a pid is gone, and `git`. A
//! helper panics when its step fails, as an `unwrap` in the test would: a broken set-up has no
//! other answer in a test, and a `Result` would only move that `unwrap` to every call.

#![expect(
    clippy::unwrap_used,
    reason = "test set-up: a failed step ends the test, and clippy.toml allows unwrap only inside #[test] fns"
)]

use std::fmt::Display;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

/// A shell for a helper's `SHELL` that reads no profile: called as `-lc <script>` (the login
/// environment) or `-ilc <script>` (the command `PATH`, which the probe looks for the tools on,
/// issue #24), it runs the script with the environment it was given, so the helper's tools
/// are the ones on the `PATH` the test set (e2e's `PLAIN_SHELL`). A machine's profile would put
/// its own folders first, and its real `claude` or `gh` with them.
pub const PLAIN_SHELL: &str = "#!/bin/sh\nexec /bin/sh -c \"$2\"\n";

/// Writes [`PLAIN_SHELL`] at `path`, for a helper's `SHELL`.
///
/// # Panics
/// As [`script`].
pub fn plain_shell(path: &Path) {
    script(path, PLAIN_SHELL);
}

/// Writes an executable script at `path`. The test process never opens it for writing: another
/// test's fork would inherit that fd until its `exec`, and running the script meanwhile fails
/// with `ETXTBSY`. So the text goes to a source file beside it (`<path>.src`) and `cp`, a
/// process of its own, makes the script.
///
/// # Panics
/// A write, the `cp` or the `chmod` failed.
pub fn script(path: &Path, text: &str) {
    let source = path.with_extension("src");
    fs::write(&source, text).unwrap();
    let copied = Command::new("cp").arg(&source).arg(path).status().unwrap();
    assert!(copied.success());
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Whether process `pid` is gone: no such process, or a zombie waiting to be reaped (`ps`, so
/// macOS answers it too).
///
/// # Panics
/// `ps` could not run.
#[must_use]
pub fn gone(pid: impl Display) -> bool {
    let output = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let stat = String::from_utf8_lossy(&output.stdout);
    stat.trim().is_empty() || stat.trim_start().starts_with('Z')
}

/// Runs `git args` in `dir` for a test's own set-up; its trimmed stdout. Nothing of the
/// developer's reaches it: a fixed identity, no signing, no system or global config (neither
/// `~/.gitconfig` nor `XDG_CONFIG_HOME`'s), and `dir` as `HOME`.
///
/// # Panics
/// `git` could not run or failed: the panic holds its stderr.
#[expect(
    clippy::must_use_candidate,
    reason = "most callers run git for what it does, and drop its stdout"
)]
pub fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=reviewer-a",
            "-c",
            "user.email=reviewer-a@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .env("HOME", dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}
