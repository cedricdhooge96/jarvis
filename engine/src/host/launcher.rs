//! A host's launcher: the argv that starts its helper, and how long the helper may take to
//! answer `hello`.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest as _, Sha256};
use tokio::process::Command;

use super::{ssh, wsl};

/// How long a helper on this machine may take to answer `hello`.
const LOCAL_HELLO_TIMEOUT: Duration = Duration::from_secs(10);

/// Characters of an owner: the first 16 hex characters of a SHA-256.
const OWNER_LEN: usize = 16;

/// Who owns the calls a helper records (`helper::pids`): the first 16 hex characters of the
/// SHA-256 of the engine's data folder path (made absolute when it can be). A second Jarvis
/// has another data folder, so another owner, and its helpers never stop these calls.
#[must_use]
pub fn owner_of(data_dir: &Path) -> String {
    let path = data_dir
        .canonicalize()
        .unwrap_or_else(|_| data_dir.to_path_buf());
    let digest = Sha256::digest(path.as_os_str().as_encoded_bytes());
    format!("{digest:x}")[..OWNER_LEN].to_owned()
}

/// Whether `text` is an owner: 16 lowercase hex characters. It is also safe in a shell string.
#[must_use]
pub fn is_owner(text: &str) -> bool {
    text.len() == OWNER_LEN && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The argv that starts a host's helper. Every launcher runs `jarvis-engine host`, with no
/// shell in between but the remote one of an `ssh` host, which gets a fixed string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launcher {
    program: OsString,
    args: Vec<OsString>,
    hello_timeout: Duration,
    /// The last argument is a command the remote shell parses (an `ssh` host's), so more
    /// arguments are appended to that string, not added to the argv.
    remote_shell: bool,
}

impl Launcher {
    /// The `local` host's launcher: this binary, as `<current_exe> host`.
    ///
    /// # Errors
    /// The error of [`std::env::current_exe`].
    pub(crate) fn local() -> io::Result<Self> {
        std::env::current_exe().map(Self::local_at)
    }

    /// A `local` launcher of the engine binary at `helper`, as `<helper> host`.
    #[must_use]
    pub fn local_at(helper: impl Into<PathBuf>) -> Self {
        Self {
            program: helper.into().into_os_string(),
            args: vec!["host".into()],
            hello_timeout: LOCAL_HELLO_TIMEOUT,
            remote_shell: false,
        }
    }

    /// A `wsl` host's launcher: the helper under `home` in `distro`, through `program`
    /// (`wsl.exe` but in a test). The first `wsl.exe` call can boot the VM, so `hello` gets
    /// [`wsl::BOOT_TIMEOUT`].
    #[must_use]
    pub(crate) fn wsl(program: &Path, distro: &str, home: &str) -> Self {
        Self {
            program: program.into(),
            args: wsl::helper_args(distro, home)
                .into_iter()
                .map(OsString::from)
                .collect(),
            hello_timeout: wsl::BOOT_TIMEOUT,
            remote_shell: false,
        }
    }

    /// An `ssh` host's launcher: `program`, the system's `ssh` but in a test, to the helper
    /// behind `alias`. `hello` gets [`ssh::HELLO_TIMEOUT`], past ssh's own connect timeout.
    #[must_use]
    pub fn ssh(program: &Path, alias: &str) -> Self {
        Self {
            program: program.into(),
            args: ssh::helper_args(alias)
                .into_iter()
                .map(OsString::from)
                .collect(),
            hello_timeout: ssh::HELLO_TIMEOUT,
            remote_shell: true,
        }
    }

    /// The same launcher, whose helper gets `--owner <owner>` (`helper::pids`); with no owner,
    /// the helper records and stops nothing. An `owner` that [`is_owner`] refuses is left out.
    #[must_use]
    pub fn owned_by(mut self, owner: Option<&str>) -> Self {
        let Some(owner) = owner.filter(|owner| is_owner(owner)) else {
            return self;
        };
        match self.args.last_mut() {
            // Hex only, so the remote shell parses nothing more than two words.
            Some(command) if self.remote_shell => {
                command.push(format!(" --owner {owner}"));
            }
            _ => self.args.extend(["--owner".into(), owner.into()]),
        }
        self
    }

    /// How long the helper may take to answer `hello`.
    #[must_use]
    pub(crate) fn hello_timeout(&self) -> Duration {
        self.hello_timeout
    }

    /// The command that starts the helper, without a console window on Windows. Its stdio is
    /// the caller's to set.
    pub(crate) fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.args);
        #[cfg(windows)]
        command.creation_flags(wsl::CREATE_NO_WINDOW);
        command
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::{OsStr, OsString};
    use std::path::Path;
    use std::time::Duration;

    use super::{Launcher, Sha256, is_owner, owner_of, wsl};
    use sha2::Digest as _;

    /// The program and its arguments, as `command` runs them.
    fn argv(launcher: &Launcher) -> Vec<OsString> {
        let command = launcher.command();
        let command = command.as_std();
        std::iter::once(command.get_program())
            .chain(command.get_args())
            .map(OsStr::to_owned)
            .collect()
    }

    #[test]
    fn the_local_launcher_runs_this_binary_with_host() {
        let exe = std::env::current_exe().unwrap();
        assert_eq!(
            argv(&Launcher::local().unwrap()),
            [exe.into_os_string(), OsString::from("host")]
        );
    }

    #[test]
    fn the_wsl_launcher_runs_the_distros_helper_through_wsl_exe() {
        let launcher = Launcher::wsl(Path::new(wsl::WSL_EXE), "Ubuntu", "/home/me");
        assert_eq!(
            argv(&launcher),
            [
                "wsl.exe",
                "-d",
                "Ubuntu",
                "--cd",
                "/home/me",
                "--exec",
                "/home/me/.local/share/jarvis-app/bin/jarvis-engine",
                "host",
                "--login-env"
            ]
            .map(OsString::from)
        );
        assert_eq!(launcher.hello_timeout(), Duration::from_secs(90));
    }

    /// Spec §4.2, verbatim: the alias after `--`, the remote command as one argv element.
    #[test]
    fn the_ssh_launcher_runs_the_fixed_command_behind_the_alias() {
        let launcher = Launcher::ssh(Path::new("ssh"), "acme-box");
        assert_eq!(
            argv(&launcher),
            [
                "ssh",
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
                "--",
                "acme-box",
                r#""$HOME/.local/share/jarvis-app/bin/jarvis-engine" host --login-env"#,
            ]
            .map(OsString::from)
        );
        assert_eq!(launcher.hello_timeout(), Duration::from_secs(30));
    }

    const OWNER: &str = "0123456789abcdef";

    #[test]
    fn an_owner_is_two_more_arguments_of_a_local_or_wsl_helper() {
        let local = Launcher::local_at("/opt/jarvis-engine").owned_by(Some(OWNER));
        assert_eq!(
            argv(&local),
            ["/opt/jarvis-engine", "host", "--owner", OWNER].map(OsString::from)
        );
        let wsl =
            Launcher::wsl(Path::new(wsl::WSL_EXE), "Ubuntu", "/home/me").owned_by(Some(OWNER));
        assert_eq!(
            argv(&wsl)[argv(&wsl).len() - 4..],
            ["host", "--login-env", "--owner", OWNER].map(OsString::from)
        );
    }

    #[test]
    fn an_owner_is_appended_to_the_remote_command_of_an_ssh_helper() {
        let launcher = Launcher::ssh(Path::new("ssh"), "acme-box").owned_by(Some(OWNER));
        let args = argv(&launcher);
        assert_eq!(
            args[args.len() - 1],
            OsString::from(format!(
                r#""$HOME/.local/share/jarvis-app/bin/jarvis-engine" host --login-env --owner {OWNER}"#
            ))
        );
        // Still one remote command after the alias.
        assert_eq!(args[args.len() - 2], OsString::from("acme-box"));
    }

    #[test]
    fn no_owner_or_a_bad_one_changes_nothing() {
        let plain = Launcher::local_at("/opt/jarvis-engine");
        assert_eq!(plain.clone().owned_by(None), plain);
        assert_eq!(plain.clone().owned_by(Some("not-hex; rm -rf /")), plain);
        assert_eq!(plain.clone().owned_by(Some("ABCDEF0123456789")), plain);
    }

    #[test]
    fn the_owner_is_16_hex_characters_of_the_sha_256_of_the_path() {
        let dir = tempfile::tempdir().unwrap();
        let owner = owner_of(dir.path());
        assert!(is_owner(&owner), "{owner}");
        assert_eq!(owner, owner_of(dir.path()));
        // The SHA-256 of the canonical path text, first 8 bytes.
        let canonical = dir.path().canonicalize().unwrap();
        let digest = Sha256::digest(canonical.to_str().unwrap().as_bytes());
        let expected = format!("{digest:x}")[..16].to_owned();
        assert_eq!(owner, expected);
        // Another data folder, another owner; a path spelled with `..` is the same folder.
        let other = tempfile::tempdir().unwrap();
        assert_ne!(owner, owner_of(other.path()));
        assert_eq!(
            owner,
            owner_of(&dir.path().join("..").join(dir.path().file_name().unwrap()))
        );
    }

    #[test]
    fn the_ssh_launcher_runs_the_program_it_is_given() {
        let launcher = Launcher::ssh(Path::new("/stub/ssh"), "acme-box");
        assert_eq!(argv(&launcher)[0], OsString::from("/stub/ssh"));
    }
}
