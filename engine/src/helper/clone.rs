//! The `clone` frame (helper protocol 7, user-flow P5 D11, P5-R12, P5-R15): a repository cloned
//! into a clone folder by a recipe this helper owns. The frame names the repository's owner and
//! name, never an address: the helper checks both ([`address`]: GitHub's names only) and builds
//! `https://github.com/<owner>/<name>.git` itself.
//!
//! The recipe ([`plan`], [`argv`]): the machine's probed `git` with the publish's hardening,
//! whole, from the one builder of its fixed flags (`publish::hardened_git`: no hook, the hooks
//! folder the engine never makes, `core.fsmonitor=false`, `protocol.ext.allow=never`,
//! `core.sshCommand=ssh`), the GitHub CLI's credentials on the command only (`-c
//! credential.helper= -c credential.helper=!<gh> auth git-credential`, the probed `gh`; with no
//! `gh`, only `-c credential.helper=`: no helper of the user's runs, and git's own refusal says
//! why), then `clone --no-recurse-submodules -- <address>
//! <root>/<name>`. No submodule is cloned (its Setup's install step can fetch them) and nothing
//! is written to `~/.gitconfig`. Refused unless `root` is absolute, with no `..`, under the
//! helper's home and under no hidden folder of it, and `<root>/<name>` does not exist; `root`
//! is made when it is missing. `root` is checked by its text: a clone folder that is a symlink
//! out of the home passes (the desktop sets the clone folders, and a linked one is a real
//! setup; review M1).
//!
//! It runs in a session of its own with stdin `/dev/null`, no terminal and
//! `GIT_TERMINAL_PROMPT=0` (no prompt can wait), at most [`CLONE_TIMEOUT`]; `cancel` and the
//! helper's exit stop its group. Its one `exit` carries the tail of git's output and, once it
//! ended `0`, the new folder's real `path` (the trust key a later `trust` names). A clone that
//! did not end `0` leaves no clone behind (issue #74): git removes the folder it made when it
//! fails, and what is left when it could not (stopped past its grace, or a git that left it) is
//! removed before the `exit` goes out, but only a half-made clone of this same repository, its
//! `.git/config` naming it as `origin` the way the scan reads it ([`super::clones::repo_at`]):
//! a scan while git ran may have listed that folder, and the next one must not find it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::sync::oneshot;

use super::command;
#[cfg(unix)]
use super::exec;
use super::exec::{Limits, Refusal, Started};
use crate::domain::RepoName;
use crate::domain::publish::{NO_HOOKS, hardened_git};
use crate::host::protocol::{HelperErrorCode, HelperReply, OutputKeep};

/// How long a clone may run before its group is stopped.
pub(crate) const CLONE_TIMEOUT: Duration = Duration::from_mins(30);

/// The longest GitHub owner name.
const OWNER_MAX: usize = 39;

/// The longest GitHub repository name.
const NAME_MAX: usize = 100;

/// A checked clone: the repository, the folder it makes, the clone folder it goes into and the
/// argv.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Planned {
    /// `owner/name`, as the frame named it.
    pub repo: RepoName,
    /// `<root>/<name>`.
    pub dest: PathBuf,
    /// The clone folder, made when missing.
    pub root: PathBuf,
    /// The git command, its program the probed `git`.
    pub argv: Vec<String>,
}

fn refused(message: String) -> Refusal {
    Refusal::new(HelperErrorCode::Refused, message)
}

/// `https://github.com/<owner>/<name>.git` once `owner` is a GitHub owner name (1 to 39 ASCII
/// letters, digits and `-`, not led or ended by `-`) and `name` a GitHub repository name (1 to
/// 100 ASCII letters, digits, `.`, `_` and `-`, not led by `-` or `.`: a clone in a hidden
/// folder is one the scan skips, review M2).
///
/// # Errors
/// A `refused` [`Refusal`] naming the bad part.
pub(crate) fn address(owner: &str, name: &str) -> Result<String, Refusal> {
    let owner_ok = (1..=OWNER_MAX).contains(&owner.len())
        && owner
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && !owner.starts_with('-')
        && !owner.ends_with('-');
    if !owner_ok {
        return Err(refused(format!("{owner:?} is not a GitHub owner name")));
    }
    let name_ok = (1..=NAME_MAX).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        && !name.starts_with(['-', '.']);
    if !name_ok {
        return Err(refused(format!("{name:?} is not a GitHub repository name")));
    }
    Ok(format!("https://github.com/{owner}/{name}.git"))
}

/// The clone's argv: [`hardened_git`] (with `gh` as the one credential helper), its program
/// `git`, then `clone --no-recurse-submodules -- <url> <dest>`.
#[must_use]
pub(crate) fn argv(
    git: &Path,
    gh: Option<&Path>,
    hooks: &Path,
    url: &str,
    dest: &Path,
) -> Vec<String> {
    let mut argv = hardened_git(gh, hooks);
    argv[0] = git.display().to_string();
    if gh.is_none() {
        // Review M3: with no `gh`, still no helper of the user's (a Git Credential Manager
        // would open a dialog): git's own refusal says why a private clone failed.
        argv.splice(1..1, ["-c".to_owned(), "credential.helper=".to_owned()]);
    }
    argv.extend([
        "clone".to_owned(),
        "--no-recurse-submodules".to_owned(),
        "--".to_owned(),
        url.to_owned(),
        dest.display().to_string(),
    ]);
    argv
}

/// The clone of `owner/name` into `root` on a helper whose home is `home`, with the probed
/// `git` and `gh`.
///
/// # Errors
/// A `refused` [`Refusal`]: a bad owner or name ([`address`]), no home folder, no `git`, a
/// `root` that is not absolute, holds `..` or is outside the home, or a `<root>/<name>` that
/// exists.
pub(crate) fn plan(
    (owner, name): (&str, &str),
    root: &Path,
    home: Option<&Path>,
    (git, gh): (Option<&Path>, Option<&Path>),
) -> Result<Planned, Refusal> {
    let url = address(owner, name)?;
    let repo = RepoName::new(format!("{owner}/{name}"))
        .map_err(|_| refused(format!("{owner}/{name} is not a repository name")))?;
    let Some(home) = home else {
        return Err(refused("this machine reported no home folder".to_owned()));
    };
    // Review M2: never outside the home, nor under `~/.ssh`, `~/.config` or any hidden folder of
    // it; the controller's `host::clone_root` reads the same rule.
    if let Some(why) = crate::domain::clone_folder::refusal(root, home) {
        return Err(refused(why));
    }
    let dest = root.join(name);
    if dest.symlink_metadata().is_ok() {
        return Err(refused(format!("the folder {} exists", dest.display())));
    }
    let Some(git) = git else {
        return Err(refused("this machine has no git".to_owned()));
    };
    let argv = argv(git, gh, &home.join(NO_HOOKS), &url, &dest);
    Ok(Planned {
        repo,
        dest,
        root: root.to_path_buf(),
        argv,
    })
}

/// Starts `planned`: its clone folder made when missing, then git in a session of its own,
/// stdin `/dev/null`, `GIT_TERMINAL_PROMPT=0`.
///
/// # Errors
/// The folder could not be made, or the spawn failed.
#[cfg(unix)]
pub(crate) fn start(planned: &Planned) -> std::io::Result<Started> {
    std::fs::create_dir_all(&planned.root)?;
    exec::spawn_in_session(command(planned)?)
}

/// `planned` as the command [`start`] spawns, in its clone folder.
///
/// # Errors
/// An empty argv.
#[cfg(unix)]
pub(crate) fn command(planned: &Planned) -> std::io::Result<tokio::process::Command> {
    let (program, args) = planned
        .argv
        .split_first()
        .ok_or_else(|| std::io::Error::other("an empty clone argv"))?;
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .current_dir(&planned.root)
        // No prompt can wait: git asks no question (it has no terminal), nor does a Git
        // Credential Manager the user's config might still name.
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never");
    Ok(command)
}

/// No clone runs off Unix (a Windows machine is phase 4).
///
/// # Errors
/// Always.
#[cfg(not(unix))]
pub(crate) fn start(_planned: &Planned) -> std::io::Result<Started> {
    Err(std::io::Error::other("no clone recipe runs on this system"))
}

/// Runs a started clone to its end (or [`CLONE_TIMEOUT`], or `stop`): its `exit` with the tail
/// of git's output, and `path` the new folder's real path once it ended `0`. Any other end
/// first removes the half-made clone `planned` left ([`discard_unfinished`]).
pub(crate) async fn run(
    id: String,
    started: Started,
    planned: Planned,
    grace: Duration,
    stop: oneshot::Receiver<()>,
) -> HelperReply {
    let limits = Limits {
        timeout: CLONE_TIMEOUT,
        grace,
    };
    let mut reply = command::run(id, started, limits, stop, OutputKeep::Tail).await;
    let Planned { repo, dest, .. } = planned;
    if let HelperReply::Exit {
        code: Some(0),
        path,
        ..
    } = &mut reply
    {
        *path = Some(dest.canonicalize().unwrap_or(dest));
    } else {
        // Before the `exit`: the controller scans the machine again once it reads it.
        let _ = tokio::task::spawn_blocking(move || discard_unfinished(&dest, &repo)).await;
    }
    reply
}

/// Removes `dest` once it is a clone of `repo` (its `.git/config` names it as `origin`, as the
/// scan reads it): what a clone that did not end `0` left there is no clone. Anything else at
/// `dest` (nothing, a folder git never wrote a config in, another repository's clone) is left
/// as it is.
fn discard_unfinished(dest: &Path, repo: &RepoName) {
    if super::clones::repo_at(dest).as_ref() != Some(repo) {
        return;
    }
    if let Err(error) = std::fs::remove_dir_all(dest) {
        tracing::warn!(%error, path = %dest.display(), "a failed clone's folder was not removed");
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{address, argv, discard_unfinished, plan};
    use crate::domain::RepoName;
    use crate::domain::publish::{fetch_argv, hardened_git};
    use crate::host::protocol::HelperErrorCode;

    const GIT: &str = "/usr/bin/git";
    const GH: &str = "/home/me/.local/bin/gh";

    fn home() -> PathBuf {
        PathBuf::from("/home/me")
    }

    /// The argv of a clone of acme/demo into `/home/me/Repositories`.
    fn planned_argv(gh: Option<&Path>) -> Vec<String> {
        let home = tempfile::tempdir().unwrap();
        let planned = plan(
            ("acme", "demo"),
            &home.path().join("Repositories"),
            Some(home.path()),
            (Some(Path::new(GIT)), gh),
        )
        .unwrap();
        planned
            .argv
            .into_iter()
            .map(|word| word.replace(&home.path().display().to_string(), "/home/me"))
            .collect()
    }

    /// P5-R15: no hook (the unmade hooks folder), no file monitor, no `ext::` transport, `ssh`
    /// as the ssh program, and no submodule. Unix only: no clone runs off Unix ([`start`]), and
    /// the argv's paths are this machine's own (a Windows helper's would join with `\`).
    #[cfg(unix)]
    #[test]
    fn the_clone_runs_with_no_hooks_no_submodules_and_no_ext_transport() {
        let argv = planned_argv(None);
        assert_eq!(
            argv,
            [
                GIT,
                "-c",
                "credential.helper=",
                "-c",
                "core.hooksPath=/home/me/.local/share/jarvis-app/no-hooks",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "protocol.ext.allow=never",
                "-c",
                "core.sshCommand=ssh",
                "clone",
                "--no-recurse-submodules",
                "--",
                "https://github.com/acme/demo.git",
                "/home/me/Repositories/demo"
            ]
        );
    }

    /// P5-R15: the clone and the base fetch begin with the same hardening, from one builder:
    /// the clone's flags before `clone` are exactly the fetch's before `fetch`.
    #[test]
    fn the_clone_and_the_fetch_share_one_hardening_builder() {
        let hooks = home().join(".local/share/jarvis-app/no-hooks");
        let gh = Path::new(GH);
        let clone = argv(
            Path::new("git"),
            Some(gh),
            &hooks,
            "https://github.com/acme/demo.git",
            Path::new("/home/me/Repositories/demo"),
        );
        let fetch = fetch_argv((Some(gh), true), &hooks, "main");
        let before = |argv: &[String], word: &str| {
            argv.iter()
                .take_while(|arg| arg.as_str() != word)
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(before(&clone, "clone"), before(&fetch, "fetch"));
        assert_eq!(before(&clone, "clone"), hardened_git(Some(gh), &hooks));
    }

    /// P5-R12: `gh` is the one credential helper, on the command only; every other helper is
    /// cleared first. No setting is written: the argv is the whole of it.
    #[test]
    fn the_clone_gets_gh_credentials_on_its_command_only() {
        let argv = planned_argv(Some(Path::new(GH)));
        assert_eq!(
            argv[..5],
            [
                GIT,
                "-c",
                "credential.helper=",
                "-c",
                "credential.helper=!/home/me/.local/bin/gh auth git-credential"
            ]
        );
        assert!(!argv.iter().any(|word| word.contains("setup-git")));
        assert!(
            !argv
                .iter()
                .any(|word| word == "--global" || word == "config")
        );
    }

    /// D11: the address is GitHub's, built from an owner and a name the helper checked.
    #[test]
    fn the_clone_address_is_built_from_a_checked_owner_and_name() {
        assert_eq!(
            address("acme", "demo").unwrap(),
            "https://github.com/acme/demo.git"
        );
        assert_eq!(
            address("a-b2", "jarvis_hud.v2").unwrap(),
            "https://github.com/a-b2/jarvis_hud.v2.git"
        );
    }

    /// D11: a frame whose owner or name is no GitHub name is refused before anything runs: no
    /// path, no option, no other host.
    #[test]
    fn a_clone_frame_with_a_bad_owner_or_name_is_refused() {
        for (owner, name) in [
            ("", "demo"),
            ("-acme", "demo"),
            ("acme-", "demo"),
            ("ac/me", "demo"),
            ("acme", ".."),
            ("acme", "."),
            ("acme", "-u"),
            ("acme", "de/mo"),
            ("acme", "demo@evil.com:x"),
            ("acme", ""),
            ("evil.com", "demo"),
        ] {
            let refusal = address(owner, name).unwrap_err();
            assert_eq!(refusal.code, HelperErrorCode::Refused, "{owner}/{name}");
        }
        let long = "a".repeat(40);
        assert!(address(&long, "demo").is_err());
    }

    /// Review M3: a machine with no `gh` still clears the user's own credential helpers (a
    /// Git Credential Manager would open a dialog), and git may ask no question at all.
    #[cfg(unix)]
    #[test]
    fn a_machine_with_no_gh_still_clears_the_users_credential_helpers() {
        let argv = planned_argv(None);
        assert_eq!(argv[1..3], ["-c", "credential.helper="]);
        assert!(!argv.iter().any(|word| word.contains("git-credential")));
        let home = tempfile::tempdir().unwrap();
        let planned = plan(
            ("acme", "demo"),
            &home.path().join("Repositories"),
            Some(home.path()),
            (Some(Path::new(GIT)), None),
        )
        .unwrap();
        let command = super::command(&planned).unwrap();
        let envs: Vec<_> = command.as_std().get_envs().collect();
        assert!(
            envs.contains(&(
                std::ffi::OsStr::new("GIT_TERMINAL_PROMPT"),
                Some(std::ffi::OsStr::new("0"))
            )),
            "{envs:?}"
        );
    }

    /// Review M2: a name led by `.` is refused (it would clone into a hidden folder the scan
    /// skips), and so is a clone folder under a hidden folder of the home (`~/.ssh`,
    /// `~/.config`).
    #[test]
    fn a_clone_never_goes_into_a_hidden_folder() {
        assert!(address("acme", ".github").is_err());
        let home = tempfile::tempdir().unwrap();
        let tools = (Some(Path::new(GIT)), None);
        for hidden in [".ssh", ".config/git", "code/.cache"] {
            let refusal = plan(
                ("acme", "demo"),
                &home.path().join(hidden),
                Some(home.path()),
                tools,
            )
            .unwrap_err();
            assert!(refusal.message.contains("hidden"), "{hidden}: {refusal:?}");
        }
        assert!(plan(("acme", "demo"), home.path(), Some(home.path()), tools).is_ok());
    }

    /// D11: a clone never goes into a folder that exists, nor outside the home folder.
    #[test]
    fn a_clone_into_an_existing_folder_is_refused() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("Repositories");
        std::fs::create_dir_all(root.join("demo")).unwrap();
        let tools = (Some(Path::new(GIT)), None);
        let refusal = plan(("acme", "demo"), &root, Some(home.path()), tools).unwrap_err();
        assert!(refusal.message.ends_with("demo exists"), "{refusal:?}");
        for outside in [
            PathBuf::from("/srv/code"),
            home.path().join("../other"),
            PathBuf::from("Repositories"),
        ] {
            let refusal = plan(("acme", "demo"), &outside, Some(home.path()), tools).unwrap_err();
            assert!(
                refusal
                    .message
                    .contains("is not a folder under the home folder"),
                "{refusal:?}"
            );
        }
        assert!(
            plan(("acme", "demo"), &root, None, tools).is_err(),
            "no home"
        );
        assert!(
            plan(("acme", "api"), &root, Some(home.path()), (None, None)).is_err(),
            "no git"
        );
        assert!(plan(("acme", "api"), &root, Some(home.path()), tools).is_ok());
    }

    /// A folder at `<root>/<name>` with a `.git/config` whose `origin` is `url`.
    fn half_made(root: &Path, name: &str, url: &str) -> PathBuf {
        let dest = root.join(name);
        std::fs::create_dir_all(dest.join(".git")).unwrap();
        std::fs::write(
            dest.join(".git").join("config"),
            format!("[remote \"origin\"]\n\turl = {url}\n"),
        )
        .unwrap();
        dest
    }

    /// Issue #74: what a clone that did not end `0` left is removed once it is a clone of the
    /// repository asked for, so no scan lists it after the failure.
    #[test]
    fn a_failed_clones_half_made_folder_is_removed() {
        let root = tempfile::tempdir().unwrap();
        let dest = half_made(root.path(), "demo", "https://github.com/acme/demo.git");
        discard_unfinished(&dest, &RepoName::new("acme/demo").unwrap());
        assert!(!dest.exists());
    }

    /// Issue #74: a folder that is no clone of the repository asked for is never removed: another
    /// repository's clone of the same name, or a folder git wrote no config in.
    #[test]
    fn a_failed_clone_leaves_a_folder_that_is_not_its_own() {
        let root = tempfile::tempdir().unwrap();
        let repo = RepoName::new("acme/demo").unwrap();
        let other = half_made(root.path(), "demo", "https://github.com/globex/demo.git");
        discard_unfinished(&other, &repo);
        assert!(other.join(".git").join("config").is_file());
        let plain = root.path().join("plain");
        std::fs::create_dir_all(plain.join("src")).unwrap();
        discard_unfinished(&plain, &repo);
        assert!(plain.join("src").is_dir());
    }
}
