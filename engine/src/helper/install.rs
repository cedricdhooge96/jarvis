//! The `install` frame (helper protocol 7, user-flow P5 D6, D8, P5-R15): a tool installed with
//! its official installer, by a recipe this helper owns. The controller names only the tool;
//! the program, the addresses and the checks are fixed here.
//!
//! Each recipe is a fixed POSIX `sh` script run as `/bin/sh -c <script> jarvis-install <args>`:
//! the values (the addresses, the system and the CPU) reach it as its positional arguments,
//! never inside its text. It runs in a session of its own with stdin `/dev/null` and no
//! terminal (`exec::spawn_in_session`), at most [`INSTALL_TIMEOUT`]; `cancel`, the timeout and
//! the helper's exit stop its whole group. Its `out` frames are whole lines, each line with a
//! secret dropped. Each script's temp folder goes with it, also on a TERM (dash runs no `EXIT`
//! trap on a signal without a trap of its own, so a TERM trap exits through it); a KILL after
//! the grace leaves it. Every `curl` is `curl -q …`: no `~/.curlrc` changes how it downloads.
//!
//! - `claude` (C4): the official script downloaded to a temp file, then `bash <file>` with
//!   stdin `/dev/null` (never `curl … | bash </dev/null`: the redirect takes the pipe's place,
//!   bash reads nothing and the recipe "succeeds" with nothing installed). It fails when the
//!   script ends and `~/.local/bin/claude` is not there or does not answer `--version` (a
//!   reinstall's old file that no longer runs counts as no install; one that still runs counts
//!   as installed: the official script replaces it in place).
//! - `gh` (P5-R15): the newest release's version read from the GitHub API, its archive for this
//!   machine and `gh_<v>_checksums.txt` downloaded to a temp folder, the archive's exact line
//!   checked (the file name equal, never a substring), and only then `bin/gh` unpacked and moved
//!   into `~/.local/bin` last (a `.part` file, then a rename). No checksums file, no line, more
//!   than one line or a difference stops it and changes nothing. Linux only (amd64, arm64): the
//!   macOS archive is a zip that Task 20 checks on a Mac first; any other machine is refused.
//!
//! A `base` (the fakes' download address, `testkit::installer`) takes the place of each
//! official address's scheme and host; a release helper refuses it whatever the tool.

use std::time::Duration;

use tokio::sync::{mpsc, oneshot};

use super::exec::{self, Limits, Refusal, Sink, Started};
use crate::domain::tools::Tool;
use crate::host::protocol::{HelperErrorCode, HelperReply};

/// How long an install may run before its group is stopped (D6).
pub(crate) const INSTALL_TIMEOUT: Duration = Duration::from_mins(10);

/// Why a release helper refuses an `install` with a `base`.
pub(crate) const BASE_IN_A_RELEASE: &str =
    "an install base is the tests' download address; a release helper takes none";

/// The official Claude Code installer.
const CLAUDE_INSTALLER: &str = "https://claude.ai/install.sh";

/// The GitHub API, where the newest GitHub CLI release is read.
const GITHUB_API: &str = "https://api.github.com";

/// GitHub, where the release's files are downloaded.
const GITHUB: &str = "https://github.com";

/// The `$0` of a recipe's script, as `ps` shows it.
#[cfg(unix)]
const SCRIPT_NAME: &str = "jarvis-install";

/// The folders a recipe's `PATH` ends with, so `curl`, `tar` and `bash` are found when the
/// helper's own `PATH` is short.
#[cfg(unix)]
const SYSTEM_PATH: &str = "/usr/local/bin:/usr/bin:/bin";

/// The `claude` recipe: `$1` the installer's address, `$2` the protocols curl may use.
const CLAUDE_SCRIPT: &str = r#"set -eu
: "${HOME:?}"
url=$1 proto=$2
fail() { echo "$1: nothing installed" >&2; exit 1; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 143' HUP INT TERM
echo "Downloading the Claude Code installer"
curl -q -fsSL --proto "$proto" --proto-redir "$proto" -o "$tmp/install.sh" "$url" \
  || fail "the download of the Claude Code installer failed"
bash "$tmp/install.sh" </dev/null
[ -x "$HOME/.local/bin/claude" ] \
  || { echo "the installer ended, but ~/.local/bin/claude is not there" >&2; exit 1; }
"$HOME/.local/bin/claude" --version </dev/null >/dev/null 2>&1 \
  || { echo "the installer ended, but ~/.local/bin/claude does not run" >&2; exit 1; }
echo "Claude Code is in ~/.local/bin"
"#;

/// The `gh` recipe: `$1` the API's address, `$2` the downloads' address, `$3` the release's
/// word for the system, `$4` its word for the CPU, `$5` the protocols curl may use.
const GH_SCRIPT: &str = r#"set -eu
: "${HOME:?}"
api=$1 dl=$2 os=$3 arch=$4 proto=$5
fail() { echo "$1: nothing installed" >&2; exit 1; }
get() { curl -q -fsSL --proto "$proto" --proto-redir "$proto" -o "$2" "$1"; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 143' HUP INT TERM
echo "Reading the newest GitHub CLI release"
get "$api/repos/cli/cli/releases/latest" "$tmp/latest.json" \
  || fail "the newest GitHub CLI release could not be read"
v=$(tr -d '\n' <"$tmp/latest.json" \
  | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"v\([0-9][0-9.]*\)".*/\1/p')
case $v in ''|*[!0-9.]*) fail "the newest GitHub CLI release names no version" ;; esac
top="gh_${v}_${os}_${arch}"
file="$top.tar.gz"
sums="gh_${v}_checksums.txt"
release="$dl/cli/cli/releases/download/v$v"
echo "Downloading $file"
get "$release/$file" "$tmp/$file" || fail "the download of $file failed"
get "$release/$sums" "$tmp/$sums" || fail "the release has no checksums file"
want=$(awk -v f="$file" 'NF == 2 && $2 == f { print $1 }' "$tmp/$sums")
[ -n "$want" ] || fail "the checksums file has no line for $file"
case $want in *[!0-9a-f]*) fail "the checksums file has more than one line for $file" ;; esac
[ ${#want} -eq 64 ] || fail "the checksums file's line for $file holds no SHA-256"
if command -v sha256sum >/dev/null 2>&1; then got=$(sha256sum "$tmp/$file")
elif command -v shasum >/dev/null 2>&1; then got=$(shasum -a 256 "$tmp/$file")
else fail "this machine has no SHA-256 tool"; fi
got=${got%% *}
[ "$got" = "$want" ] || fail "the checksum of $file differs from the release's"
echo "Checking the download... ok"
mkdir "$tmp/x"
tar -xzf "$tmp/$file" -C "$tmp/x" "$top/bin/gh" || fail "$file holds no bin/gh"
[ -f "$tmp/x/$top/bin/gh" ] || fail "$file holds no bin/gh"
bin="$HOME/.local/bin"
mkdir -p "$bin"
cp "$tmp/x/$top/bin/gh" "$bin/.gh.part"
chmod 755 "$bin/.gh.part"
mv -f "$bin/.gh.part" "$bin/gh"
echo "The GitHub CLI $v is in ~/.local/bin"
"#;

/// One tool's recipe on this machine: its script and the script's arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Recipe {
    script: &'static str,
    args: Vec<String>,
}

/// The recipe of `tool` on a helper of `os` and `arch` (`std::env::consts`), from `base` in
/// place of the official addresses. Refused: a `base` on a helper that is no debug build
/// (`debug` false), a `base` that is no plain `http` or `https` address, and a machine the
/// tool's recipe has nothing for.
pub(crate) fn recipe(
    tool: Tool,
    base: Option<&str>,
    debug: bool,
    os: &str,
    arch: &str,
) -> Result<Recipe, Refusal> {
    let base = match base {
        Some(_) if !debug => return Err(refused(BASE_IN_A_RELEASE.to_owned())),
        Some(base) => Some(checked_base(base)?),
        None => None,
    };
    // A base is the fakes' loopback address, plain `http`; the official ones are `https` only.
    let proto = if base.is_some() {
        "=http,https"
    } else {
        "=https"
    };
    if !matches!(os, "linux" | "macos") {
        return Err(refused(format!(
            "Jarvis has no install recipe for {} on {os}",
            tool.label()
        )));
    }
    match tool {
        Tool::Claude => {
            let url = base.map_or_else(
                || CLAUDE_INSTALLER.to_owned(),
                |base| format!("{base}/install.sh"),
            );
            Ok(Recipe {
                script: CLAUDE_SCRIPT,
                args: vec![url, proto.to_owned()],
            })
        }
        Tool::Gh => {
            let cpu = match arch {
                "x86_64" => "amd64",
                "aarch64" => "arm64",
                other => {
                    return Err(refused(format!(
                        "Jarvis has no install recipe for the GitHub CLI on {other}"
                    )));
                }
            };
            if os != "linux" {
                return Err(refused(
                    "Jarvis has no install recipe for the GitHub CLI on macOS yet".to_owned(),
                ));
            }
            let (api, downloads) = base.map_or_else(
                || (GITHUB_API.to_owned(), GITHUB.to_owned()),
                |base| (base.clone(), base),
            );
            Ok(Recipe {
                script: GH_SCRIPT,
                args: vec![
                    api,
                    downloads,
                    "linux".to_owned(),
                    cpu.to_owned(),
                    proto.to_owned(),
                ],
            })
        }
    }
}

/// `base` without its last `/`, once it is a plain `http` or `https` address with a host and
/// no path, query, fragment or user.
fn checked_base(base: &str) -> Result<String, Refusal> {
    let plain = url::Url::parse(base).ok().filter(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.path() == "/"
    });
    match plain {
        Some(_) => Ok(base.trim_end_matches('/').to_owned()),
        None => Err(refused(format!(
            "an install base is a plain http or https address, not {base:?}"
        ))),
    }
}

fn refused(message: String) -> Refusal {
    Refusal::new(HelperErrorCode::Refused, message)
}

/// Starts `recipe` in a session of its own, stdin `/dev/null`, its `PATH` the helper's with
/// [`SYSTEM_PATH`] after it.
///
/// # Errors
/// The spawn failed.
#[cfg(unix)]
pub(crate) fn start(recipe: &Recipe) -> std::io::Result<Started> {
    exec::spawn_in_session(command(recipe))
}

/// `recipe` as the command [`start`] spawns: `/bin/sh -c <script> jarvis-install <args>`, its
/// `PATH` the helper's with [`SYSTEM_PATH`] after it, in the home folder.
#[cfg(unix)]
fn command(recipe: &Recipe) -> tokio::process::Command {
    let mut path = std::env::var_os("PATH").unwrap_or_default();
    if !path.is_empty() {
        path.push(":");
    }
    path.push(SYSTEM_PATH);
    let mut command = tokio::process::Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(recipe.script)
        .arg(SCRIPT_NAME)
        .args(&recipe.args)
        .env("PATH", path);
    if let Some(home) = std::env::home_dir() {
        command.current_dir(home);
    }
    command
}

/// No recipe runs off Unix (a Windows machine is phase 4).
///
/// # Errors
/// Always.
#[cfg(not(unix))]
pub(crate) fn start(_recipe: &Recipe) -> std::io::Result<Started> {
    Err(std::io::Error::other(
        "no install recipe runs on this system",
    ))
}

/// Runs a started recipe to its end, as an `exec` runs (its `out` frames whole lines with each
/// line that holds a secret dropped), stopped at [`INSTALL_TIMEOUT`] or when `stop` fires.
pub(crate) async fn run(
    id: String,
    started: Started,
    grace: Duration,
    stop: oneshot::Receiver<()>,
    frames: mpsc::Sender<HelperReply>,
) -> HelperReply {
    let limits = Limits {
        timeout: INSTALL_TIMEOUT,
        grace,
    };
    exec::run(id, started, limits, stop, Sink::Redacted(frames)).await
}

#[cfg(test)]
mod tests {
    use super::{BASE_IN_A_RELEASE, CLAUDE_SCRIPT, GH_SCRIPT, recipe};
    use crate::domain::tools::Tool;
    use crate::host::protocol::HelperErrorCode;

    /// The `base` is the fakes' download address: a release helper never installs from it.
    #[test]
    fn a_release_helper_refuses_an_install_base() {
        for tool in [Tool::Claude, Tool::Gh] {
            let refused =
                recipe(tool, Some("http://127.0.0.1:9/"), false, "linux", "x86_64").unwrap_err();
            assert_eq!(refused.code, HelperErrorCode::Refused);
            assert_eq!(refused.message, BASE_IN_A_RELEASE, "{tool:?}");
        }
        let debug = recipe(
            Tool::Gh,
            Some("http://127.0.0.1:9/"),
            true,
            "linux",
            "x86_64",
        );
        assert!(debug.is_ok(), "a debug helper may take it: {debug:?}");
    }

    /// The official addresses are `https` only; a base takes their scheme and host.
    #[test]
    fn a_recipe_names_the_official_addresses_or_the_base() {
        let official = recipe(Tool::Gh, None, true, "linux", "aarch64").unwrap();
        assert_eq!(official.script, GH_SCRIPT);
        assert_eq!(
            official.args,
            [
                "https://api.github.com",
                "https://github.com",
                "linux",
                "arm64",
                "=https"
            ]
        );
        let official = recipe(Tool::Claude, None, true, "linux", "x86_64").unwrap();
        assert_eq!(official.script, CLAUDE_SCRIPT);
        assert_eq!(official.args, ["https://claude.ai/install.sh", "=https"]);
        let claude = recipe(
            Tool::Claude,
            Some("http://127.0.0.1:4100/"),
            true,
            "macos",
            "aarch64",
        )
        .unwrap();
        assert_eq!(
            claude.args,
            ["http://127.0.0.1:4100/install.sh", "=http,https"]
        );
    }

    /// A machine the recipe has nothing for, and a base that is more than an address, are
    /// refused before anything runs.
    #[test]
    fn a_recipe_refuses_a_machine_it_has_nothing_for_and_a_base_with_a_path() {
        for (tool, os, arch) in [
            (Tool::Gh, "macos", "aarch64"),
            (Tool::Gh, "linux", "riscv64"),
            (Tool::Claude, "windows", "x86_64"),
        ] {
            let refused = recipe(tool, None, true, os, arch).unwrap_err();
            assert!(
                refused.message.starts_with("Jarvis has no install recipe"),
                "{refused:?}"
            );
        }
        for base in [
            "http://127.0.0.1:9/x",
            "file:///tmp",
            "http://127.0.0.1:9/?q",
            "nonsense",
        ] {
            assert!(
                recipe(Tool::Claude, Some(base), true, "linux", "x86_64").is_err(),
                "{base}"
            );
        }
    }

    /// Review M1: no `~/.curlrc` changes how a recipe downloads (`-q` first), and no curl skips
    /// the TLS check.
    #[test]
    fn every_curl_ignores_the_users_curlrc_and_never_skips_tls() {
        for script in [CLAUDE_SCRIPT, GH_SCRIPT] {
            let curls: Vec<&str> = script
                .lines()
                .filter(|line| line.contains("curl "))
                .collect();
            assert_ne!(curls.len(), 0, "{script}");
            for line in curls {
                assert!(line.contains("curl -q -"), "{line}");
                assert!(
                    !line.contains(" -k") && !line.contains("--insecure"),
                    "{line}"
                );
            }
        }
    }

    /// D6: an installer that never ends (its download hangs on a server that never answers) is
    /// stopped after ten minutes, on the paused clock, and leaves no temp folder (review I1:
    /// dash runs no `EXIT` trap on a TERM without a TERM trap).
    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn install_times_out_after_ten_minutes() {
        use crate::host::protocol::HelperReply;

        let temp = tempfile::tempdir().unwrap();
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", silent.local_addr().unwrap());
        let mut command =
            super::command(&recipe(Tool::Claude, Some(&base), true, "linux", "x86_64").unwrap());
        command
            .env("TMPDIR", temp.path())
            .env("HOME", temp.path())
            .env_remove("http_proxy")
            .env_remove("HTTP_PROXY")
            .env_remove("all_proxy")
            .env_remove("ALL_PROXY");
        let started = super::exec::spawn_in_session(command).unwrap();
        let temp_folders = || {
            std::fs::read_dir(temp.path())
                .unwrap()
                .filter_map(Result::ok)
                .filter(|entry| entry.file_name().to_string_lossy().starts_with("tmp."))
                .count()
        };
        // The recipe runs as its own process: wait (on the real clock) for its temp folder.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while temp_folders() == 0 {
            assert!(std::time::Instant::now() < deadline, "no temp folder");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        let (frames, _received) = tokio::sync::mpsc::channel(64);
        let (_stop, stopped) = tokio::sync::oneshot::channel();
        let begun = tokio::time::Instant::now();
        // From the timeout on, the runtime is kept busy, so the paused clock does not leap over
        // the TERM's grace: the recipe gets the grace a real clock gives it, to clean up.
        let ended = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let keeper = {
            let ended = std::sync::Arc::clone(&ended);
            tokio::spawn(async move {
                tokio::time::sleep(super::INSTALL_TIMEOUT).await;
                while !ended.load(std::sync::atomic::Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                    tokio::task::yield_now().await;
                }
            })
        };
        let reply = super::run(
            "i1".to_owned(),
            started,
            std::time::Duration::from_secs(5),
            stopped,
            frames,
        )
        .await;
        ended.store(true, std::sync::atomic::Ordering::SeqCst);
        keeper.await.unwrap();
        let HelperReply::Exit { timed_out, .. } = reply else {
            panic!("{reply:?}");
        };
        assert!(timed_out);
        assert!(
            begun.elapsed() >= super::INSTALL_TIMEOUT,
            "{:?}",
            begun.elapsed()
        );
        assert_eq!(temp_folders(), 0, "the temp folder is left behind");
        drop(silent);
    }
}
