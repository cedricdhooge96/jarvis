//! A WSL distro as a host: the `wsl.exe` calls, the helper's install, and the distro list.
//!
//! `wsl.exe` prints its own messages in UTF-16LE and in the user's language, so nothing here
//! reads them: a command counts by its exit code. The texts that are read are the distro
//! list, the distro's home (`pwd`) and the helper's `--version`, all under the engine's
//! control. Every call is an argv; none goes through a shell. The argv builders are pure, so
//! they are tested on every platform; only Windows has a `wsl.exe` to run them.
//!
//! [`candidates`] lists the distros Settings offers to add as hosts, each with whether it has
//! `claude` (`has_claude` copied from the shell's `modes/wsl.rs`, Ruling F3). The list is a
//! read-only look (user-flow P5, D3, P5-R2): no helper is checked, copied or started for a
//! candidate, even one the Machines screen proposes to tick, until `hosts.set` lists it. An
//! untick removes the machine, and [`remove_helper`] deletes its one file.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::task::JoinSet;
use tokio::time::timeout;
use ts_rs::TS;

use super::{HelpersDir, Installed, Target};

/// The program, the default of [`super::HostsOptions::wsl_program`]: Windows finds it in
/// `C:\Windows\System32` before any `PATH` folder, so a test passes a stub's path instead.
pub const WSL_EXE: &str = "wsl.exe";

/// The helper, under the distro's home.
const HELPER_SUBPATH: &str = ".local/share/jarvis-app/bin/jarvis-engine";

/// How long a `wsl.exe` command may take: the first one can boot the VM (up to 60 s).
pub(crate) const BOOT_TIMEOUT: Duration = Duration::from_secs(90);

/// `CREATE_NO_WINDOW`: a console child gets no window.
#[cfg(windows)]
pub(super) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Why a `wsl.exe` step failed.
#[derive(Debug, thiserror::Error)]
pub enum WslError {
    /// `wsl.exe` could not be started: WSL is not installed.
    #[error("WSL is not installed: wsl.exe could not be started")]
    Missing,
    /// The distro is not in the list `wsl.exe` gives.
    #[error("the WSL distro `{0}` does not exist")]
    DistroMissing(String),
    /// A `wsl.exe` command did not succeed; `None` when it was ended without a code or took
    /// too long.
    #[error("wsl.exe failed{}", code.map_or_else(String::new, |code| format!(" (exit code {code})")))]
    Failed {
        /// Its exit code.
        code: Option<i32>,
    },
    /// The distro's helper is not this build, and there is no Linux build to install (or the
    /// installed one still does not answer).
    #[error("the helper in the distro is {}", installed.as_deref().unwrap_or("not installed"))]
    Stale {
        /// The first line of the installed helper's `--version`, when it ran.
        installed: Option<String>,
    },
}

/// The helper in the distro, under `home`.
#[must_use]
pub fn helper_in(home: &str) -> String {
    format!("{home}/{HELPER_SUBPATH}")
}

/// Whether the output of `<helper> --version` names this build's version.
#[must_use]
pub fn version_matches(output: &str) -> bool {
    output.trim() == format!("jarvis-engine {}", env!("CARGO_PKG_VERSION"))
}

/// `path` as `wslpath` takes it: a Windows verbatim prefix (`\\?\`), which a resource folder
/// can carry, is dropped.
#[must_use]
fn windows_path_arg(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

/// The arguments of `wsl.exe` that run `argv` in `distro` with no shell in between.
#[must_use]
fn exec_args(distro: &str, argv: &[&str]) -> Vec<String> {
    ["-d", distro, "--exec"]
        .into_iter()
        .chain(argv.iter().copied())
        .map(str::to_owned)
        .collect()
}

/// The arguments of `wsl.exe` that print the distro's home: `pwd` started in `~`, which
/// `--cd` expands itself, so no shell string is needed.
#[must_use]
fn home_args(distro: &str) -> Vec<String> {
    ["-d", distro, "--cd", "~", "--exec", "pwd"]
        .map(str::to_owned)
        .to_vec()
}

/// The arguments of `wsl.exe` that start the host's helper:
/// `-d <distro> --cd <home> --exec <home>/.local/share/jarvis-app/bin/jarvis-engine host
/// --login-env`. Every path is absolute; `~` appears nowhere. `--exec` starts no shell, so the
/// helper takes the login shell's environment first, as an `ssh` host's does (R23, issue #24);
/// its probe then looks on the interactive shell's `PATH`, as on every machine.
#[must_use]
pub(crate) fn helper_args(distro: &str, home: &str) -> Vec<String> {
    let helper = helper_in(home);
    [
        "-d",
        distro,
        "--cd",
        home,
        "--exec",
        &helper,
        "host",
        "--login-env",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// The install of a new helper, as the commands run in the distro: the folder, a copy next
/// to the helper, then the rename that commits it (so a running helper is never overwritten
/// half-way), and the clean-up of the copy when the rename fails. A copy that a cut install left
/// is replaced by the next `install` (it overwrites its target), so no step removes it first.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Install {
    /// `mkdir -p <folder>`.
    pub folder: Vec<String>,
    /// `install -m 755 <source> <helper>.new`.
    pub copy: Vec<String>,
    /// `mv -f <helper>.new <helper>`.
    pub rename: Vec<String>,
    /// `rm -f <helper>.new`.
    pub clean_up: Vec<String>,
}

impl Install {
    /// The commands that install `source` (a distro path) as the helper under `home`.
    #[must_use]
    pub(crate) fn new(home: &str, source: &str) -> Self {
        let helper = helper_in(home);
        let folder = helper.trim_end_matches("/jarvis-engine").to_owned();
        let temporary = format!("{helper}.new");
        let argv = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
        Self {
            folder: argv(&["mkdir", "-p", &folder]),
            copy: argv(&["install", "-m", "755", source, &temporary]),
            rename: argv(&["mv", "-f", &temporary, &helper]),
            clean_up: argv(&["rm", "-f", &temporary]),
        }
    }
}

/// The distro names in the output of `wsl.exe -l -q`: one per line, blank lines and
/// `docker-desktop*` dropped (probing those would boot them).
#[must_use]
fn parse_distros(output: &str) -> Vec<String> {
    output
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.starts_with("docker-desktop"))
        .map(str::to_owned)
        .collect()
}

/// `wsl.exe`'s output as text. With `WSL_UTF8=1` it is UTF-8; an older `wsl.exe`, or one
/// the variable did not reach, writes UTF-16LE. A byte-order mark is dropped.
#[must_use]
fn decode_wsl_output(bytes: &[u8]) -> String {
    // Neither form is a byte-order mark away from the other in practice: UTF-16LE of ASCII
    // text has a NUL in every second byte, and UTF-8 text has none.
    let utf16 = bytes.starts_with(&[0xFF, 0xFE]) || bytes.get(1) == Some(&0);
    if utf16 {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .collect();
        String::from_utf16_lossy(&units)
            .trim_start_matches('\u{FEFF}')
            .to_owned()
    } else {
        String::from_utf8_lossy(bytes)
            .trim_start_matches('\u{FEFF}')
            .to_owned()
    }
}

/// What a finished `wsl.exe` left.
struct Output {
    code: Option<i32>,
    stdout: Vec<u8>,
}

/// Runs `wsl.exe args` to its end, with `WSL_UTF8=1` and no console window. Only a refusal
/// to start, or a timeout, is an error here; the exit code is for the caller.
async fn run(program: &Path, args: &[String]) -> Result<Output, WslError> {
    let mut command = Command::new(program);
    command
        .args(args)
        .env("WSL_UTF8", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    let output = async { super::spawn(command).await?.wait_with_output().await };
    match timeout(BOOT_TIMEOUT, output).await {
        Err(_) => Err(WslError::Failed { code: None }),
        Ok(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => Err(WslError::Missing),
        Ok(Err(error)) => {
            tracing::warn!(%error, "could not run wsl.exe");
            Err(WslError::Failed { code: None })
        }
        Ok(Ok(output)) => Ok(Output {
            code: output.status.code(),
            stdout: output.stdout,
        }),
    }
}

/// Runs `argv` in `distro` and returns its stdout when it exits 0.
async fn exec_ok(program: &Path, distro: &str, argv: &[String]) -> Result<Vec<u8>, WslError> {
    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
    let output = run(program, &exec_args(distro, &argv)).await?;
    match output.code {
        Some(0) => Ok(output.stdout),
        code => Err(WslError::Failed { code }),
    }
}

/// The distros `wsl.exe -l -q` lists, `docker-desktop*` left out.
///
/// # Errors
/// [`WslError`] when `wsl.exe` is missing or fails.
pub async fn list_distros(program: &Path) -> Result<Vec<String>, WslError> {
    let output = run(program, &["-l".to_owned(), "-q".to_owned()]).await?;
    match output.code {
        Some(0) => Ok(parse_distros(&decode_wsl_output(&output.stdout))),
        code => Err(WslError::Failed { code }),
    }
}

/// The home folder in `distro`, an absolute Linux path.
///
/// # Errors
/// [`WslError`] when `wsl.exe` is missing, the distro does not exist, or the command fails.
pub async fn home(program: &Path, distro: &str) -> Result<String, WslError> {
    let output = run(program, &home_args(distro)).await?;
    let home = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    match output.code {
        Some(0) if home.starts_with('/') => Ok(home),
        code => {
            // A distro that is not there fails with a code of `wsl.exe`'s own; the list
            // tells that apart from a command that failed inside a distro that is.
            match list_distros(program).await {
                Ok(distros) if !distros.iter().any(|name| name == distro) => {
                    Err(WslError::DistroMissing(distro.to_owned()))
                }
                _ => Err(WslError::Failed { code }),
            }
        }
    }
}

/// `resource` as the distro sees it. A Windows path becomes `/mnt/c/...` (or wherever the
/// distro mounts the drive) through `wslpath`; a path that already starts with `/` is a
/// distro path (a development run from inside WSL), which `wslpath -u` would refuse.
async fn distro_path(program: &Path, distro: &str, resource: &Path) -> Result<String, WslError> {
    let text = windows_path_arg(resource);
    if text.starts_with('/') {
        return Ok(text);
    }
    let argv = ["wslpath", "-a", "-u", &text].map(str::to_owned);
    let converted = exec_ok(program, distro, &argv).await?;
    Ok(String::from_utf8_lossy(&converted).trim().to_owned())
}

/// The first line of `<helper> --version` in `distro`, or none when it did not run (missing
/// file, wrong architecture).
async fn installed_version(
    program: &Path,
    distro: &str,
    helper: &str,
) -> Result<Option<String>, WslError> {
    let output = run(program, &exec_args(distro, &[helper, "--version"])).await?;
    let text = String::from_utf8_lossy(&output.stdout);
    Ok((output.code == Some(0)).then(|| text.lines().next().unwrap_or_default().trim().to_owned()))
}

/// Makes sure the helper under `home` in `distro` is this build, installing the Linux build of
/// `helpers` (the shell's `serve --helpers-dir`) over it when it is not, and says whether it did.
///
/// # Errors
/// [`WslError::Stale`] when the helper is not this build and `helpers` has no Linux build to
/// install (none given, or a placeholder), or the installed one still does not answer; another
/// [`WslError`] when a `wsl.exe` command fails.
pub async fn ensure_helper(
    program: &Path,
    distro: &str,
    home: &str,
    helpers: &HelpersDir,
) -> Result<Installed, WslError> {
    let helper = helper_in(home);
    let installed = installed_version(program, distro, &helper).await?;
    if installed.as_deref().is_some_and(version_matches) {
        return Ok(Installed::Kept);
    }
    let Some(build) = helpers.build_of(Target::LinuxX64) else {
        return Err(WslError::Stale { installed });
    };
    let source = distro_path(program, distro, &build).await?;
    let install = Install::new(home, &source);
    exec_ok(program, distro, &install.folder).await?;
    exec_ok(program, distro, &install.copy).await?;
    if let Err(error) = exec_ok(program, distro, &install.rename).await {
        let _ = exec_ok(program, distro, &install.clean_up).await;
        return Err(error);
    }
    // A helper that still does not answer (wrong CPU, a broken file) is not a good start.
    let installed = installed_version(program, distro, &helper).await?;
    if installed.as_deref().is_some_and(version_matches) {
        Ok(Installed::Uploaded)
    } else {
        Err(WslError::Stale { installed })
    }
}

/// The arguments of `wsl.exe` that delete the helper's one file in `distro` (D3, P5-R2), and the
/// copy a cut install left beside it (`<helper>.new`, M4): `rm -f` of their paths under `~`,
/// which `--cd` expands itself, so no shell string is needed.
#[must_use]
fn remove_args(distro: &str) -> Vec<String> {
    let copy = format!("{HELPER_SUBPATH}.new");
    [
        "-d",
        distro,
        "--cd",
        "~",
        "--exec",
        "rm",
        "-f",
        HELPER_SUBPATH,
        &copy,
    ]
    .map(str::to_owned)
    .to_vec()
}

/// Deletes the helper's file in `distro` through `program` (D3: an untick removes the
/// machine). A failure is a log line: the file stays, nothing else changes.
pub(crate) async fn remove_helper(program: &Path, distro: &str) {
    match run(program, &remove_args(distro)).await {
        Ok(Output { code: Some(0), .. }) => {
            tracing::info!(distro, "the helper's file is deleted");
        }
        Ok(Output { code, .. }) => {
            tracing::warn!(distro, ?code, "the helper's file was not deleted");
        }
        Err(error) => tracing::warn!(distro, %error, "the helper's file was not deleted"),
    }
}

/// A WSL distro Settings offers to add as a host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct HostCandidate {
    /// The distro's name, as `wsl.exe -l -q` lists it.
    pub distro: String,
    /// `~/.local/bin/claude` is executable in it.
    pub has_claude: bool,
    /// Jarvis's own tick proposal (D3, P5-C6, `machine_setup::preticked`): its look found the
    /// agent tool and it is not listed. A proposal only: the snapshot fills it.
    #[serde(default)]
    #[ts(optional, as = "Option<bool>")]
    pub proposed: bool,
}

/// The argv that checks for `claude` under `home` in `distro`.
#[must_use]
fn claude_check_args(distro: &str, home: &str) -> Vec<String> {
    exec_args(
        distro,
        &["test", "-x", &format!("{home}/.local/bin/claude")],
    )
}

/// Whether `<home>/.local/bin/claude` is executable in `distro`.
async fn has_claude(program: &Path, distro: &str, home: &str) -> bool {
    matches!(
        run(program, &claude_check_args(distro, home)).await,
        Ok(Output { code: Some(0), .. })
    )
}

/// Every distro `wsl.exe -l -q` lists (no `docker-desktop*`), in its order, each with whether
/// it has `claude`; empty when `wsl.exe` cannot list them. The distros are looked at
/// together, since each can boot a VM. `program` is `wsl.exe` but in a test
/// ([`super::HostsOptions::wsl_program`]).
pub async fn candidates(program: &Path) -> Vec<HostCandidate> {
    let names = match list_distros(program).await {
        Ok(names) => names,
        Err(error) => {
            tracing::info!(%error, "no WSL distro list");
            return Vec::new();
        }
    };
    let mut checks = JoinSet::new();
    for (index, distro) in names.into_iter().enumerate() {
        let program = program.to_path_buf();
        checks.spawn(async move {
            let has_claude = match home(&program, &distro).await {
                Ok(home) => has_claude(&program, &distro, &home).await,
                Err(error) => {
                    tracing::warn!(distro, %error, "could not find the home of a WSL distro");
                    false
                }
            };
            (
                index,
                HostCandidate {
                    distro,
                    has_claude,
                    proposed: false,
                },
            )
        });
    }
    let mut found: Vec<(usize, HostCandidate)> = checks.join_all().await;
    found.sort_by_key(|(index, _)| *index);
    found.into_iter().map(|(_, candidate)| candidate).collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{
        Install, claude_check_args, decode_wsl_output, exec_args, helper_args, helper_in,
        home_args, parse_distros, remove_args, version_matches, windows_path_arg,
    };

    /// D3: the delete is the helper's one file under `~`, with no shell.
    #[test]
    fn the_helpers_delete_removes_its_one_file_under_home() {
        assert_eq!(
            remove_args("Ubuntu"),
            [
                "-d",
                "Ubuntu",
                "--cd",
                "~",
                "--exec",
                "rm",
                "-f",
                ".local/share/jarvis-app/bin/jarvis-engine",
                ".local/share/jarvis-app/bin/jarvis-engine.new"
            ]
        );
    }

    #[test]
    fn the_claude_check_tests_the_users_local_bin_without_a_shell() {
        assert_eq!(
            claude_check_args("Ubuntu", "/home/me"),
            [
                "-d",
                "Ubuntu",
                "--exec",
                "test",
                "-x",
                "/home/me/.local/bin/claude"
            ]
        );
    }

    const UTF8: &[u8] = include_bytes!("../../tests/fixtures/wsl-l-q.txt");
    const UTF16: &[u8] = include_bytes!("../../tests/fixtures/wsl-l-q-utf16le.txt");

    #[test]
    fn the_helper_launch_uses_cd_exec_and_absolute_paths() {
        let args = helper_args("Ubuntu-24.04", "/home/me");
        assert_eq!(
            args,
            [
                "-d",
                "Ubuntu-24.04",
                "--cd",
                "/home/me",
                "--exec",
                "/home/me/.local/share/jarvis-app/bin/jarvis-engine",
                "host",
                "--login-env",
            ]
        );
        assert!(args.iter().all(|arg| !arg.contains('~')), "{args:?}");
    }

    #[test]
    fn the_home_comes_from_pwd_in_tilde_without_a_shell() {
        assert_eq!(
            home_args("Ubuntu"),
            ["-d", "Ubuntu", "--cd", "~", "--exec", "pwd"]
        );
    }

    #[test]
    fn exec_args_name_the_distro_and_skip_the_shell() {
        assert_eq!(
            exec_args("Ubuntu", &["test", "-x", "/a"]),
            ["-d", "Ubuntu", "--exec", "test", "-x", "/a"]
        );
    }

    #[test]
    fn the_helper_lives_under_the_apps_share_folder() {
        assert_eq!(
            helper_in("/home/me"),
            "/home/me/.local/share/jarvis-app/bin/jarvis-engine"
        );
    }

    #[test]
    fn the_install_copies_next_to_the_helper_and_renames_over_it() {
        let install = Install::new(
            "/home/me",
            "/mnt/c/Jarvis/helpers/x86_64-unknown-linux-musl/jarvis-engine",
        );
        let helper = "/home/me/.local/share/jarvis-app/bin/jarvis-engine";
        let copy = format!("{helper}.new");
        assert_eq!(
            install.folder,
            ["mkdir", "-p", "/home/me/.local/share/jarvis-app/bin"]
        );
        assert_eq!(
            install.copy,
            [
                "install",
                "-m",
                "755",
                "/mnt/c/Jarvis/helpers/x86_64-unknown-linux-musl/jarvis-engine",
                &copy
            ]
        );
        assert_eq!(install.rename, ["mv", "-f", &copy, helper]);
        assert_eq!(install.clean_up, ["rm", "-f", &copy]);
    }

    #[test]
    fn version_matches_only_this_builds_version() {
        let ours = format!("jarvis-engine {}\n", env!("CARGO_PKG_VERSION"));
        assert!(version_matches(&ours));
        assert!(!version_matches("jarvis-engine 0.0.0\n"));
        assert!(!version_matches(""));
    }

    /// A version bump fails here: on purpose, a reminder to look at the helper protocol.
    ///
    /// The version is the helper's whole identity (`version_matches`): any change under
    /// `engine/src/helper/`, to `engine/src/host/protocol.rs` or to what the helper does bumps the
    /// engine's version, and `HELPER_PROTOCOL` too when a frame changes. Unbumped, a host whose
    /// helper answers the same version keeps the old build.
    #[test]
    fn the_pinned_version_is_the_reminder_to_look_at_the_helper_protocol() {
        assert_eq!(env!("CARGO_PKG_VERSION"), "0.7.6");
    }

    #[test]
    fn windows_path_arg_drops_the_verbatim_prefix() {
        assert_eq!(
            windows_path_arg(Path::new(
                r"\\?\C:\Program Files\Jarvis\helpers\jarvis-engine"
            )),
            r"C:\Program Files\Jarvis\helpers\jarvis-engine"
        );
        assert_eq!(windows_path_arg(Path::new(r"C:\a\b")), r"C:\a\b");
    }

    #[test]
    fn parse_distros_skips_docker_desktop_and_blank() {
        let text = std::str::from_utf8(UTF8).unwrap();
        assert_eq!(parse_distros(text), ["Ubuntu"]);
    }

    #[test]
    fn parse_distros_keeps_every_other_name_in_order() {
        let text = "\r\nDebian\r\n\r\ndocker-desktop-data\r\nUbuntu-24.04\r\n  \r\n";
        assert_eq!(parse_distros(text), ["Debian", "Ubuntu-24.04"]);
    }

    #[test]
    fn parse_distros_of_nothing_is_empty() {
        assert_eq!(parse_distros(""), Vec::<String>::new());
    }

    #[test]
    fn decode_reads_utf8_output_as_is() {
        assert_eq!(decode_wsl_output(UTF8), "Ubuntu\r\ndocker-desktop\r\n");
    }

    #[test]
    fn decode_reads_utf16le_output() {
        assert_eq!(decode_wsl_output(UTF16), "Ubuntu\r\ndocker-desktop\r\n");
    }

    #[test]
    fn decode_drops_a_byte_order_mark_of_either_form() {
        assert_eq!(decode_wsl_output(b"\xEF\xBB\xBFUbuntu\r\n"), "Ubuntu\r\n");
        assert_eq!(
            decode_wsl_output(b"\xFF\xFEU\x00b\x00\r\x00\n\x00"),
            "Ub\r\n"
        );
    }

    #[test]
    fn utf16_and_utf8_fixtures_list_the_same_distros() {
        assert_eq!(
            parse_distros(&decode_wsl_output(UTF16)),
            parse_distros(&decode_wsl_output(UTF8))
        );
    }
}
