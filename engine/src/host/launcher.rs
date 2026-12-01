//! A host's launcher: the argv that starts its helper, and how long the helper may take to
//! answer `hello`.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::process::Command;

use super::{ssh, wsl};

/// How long a helper on this machine may take to answer `hello`.
const LOCAL_HELLO_TIMEOUT: Duration = Duration::from_secs(10);

/// The argv that starts a host's helper. Every launcher runs `jarvis-engine host`, with no
/// shell in between but the remote one of an `ssh` host, which gets a fixed string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launcher {
    program: OsString,
    args: Vec<OsString>,
    hello_timeout: Duration,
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
        }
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

    use super::{Launcher, wsl};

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

    #[test]
    fn the_ssh_launcher_runs_the_program_it_is_given() {
        let launcher = Launcher::ssh(Path::new("/stub/ssh"), "acme-box");
        assert_eq!(argv(&launcher)[0], OsString::from("/stub/ssh"));
    }
}
