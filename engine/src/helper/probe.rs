//! The tool probe: where `claude`, `gh` and `git` are on a host.
//!
//! An override from the host's settings wins when it is an executable file. Otherwise each
//! folder of `PATH` is tried in order. In WSL, `PATH` folders under `/mnt/` (the Windows
//! drives) are skipped, so a Windows `claude.exe` never stands in for the Linux one.
//!
//! The folder an install from Jarvis puts a tool in, `~/.local/bin`, is searched after `PATH`
//! when `PATH` lacks it ([`with_local_bin`], C4): a new login shell puts it on `PATH` only once
//! the folder exists, so the first probe after an install would not find the tool.
//!
//! [`api_key_set`] says whether an API key is set (user-flow P5, D16): a flag, never the value.
//!
//! The `PATH` the probe searches is the command `PATH` (`command::command_env`: the user's
//! interactive shell's, else the helper's own), so a Worker gets the `PATH` a check runs on
//! (issue #24). [`started_without_shell_path`] says the helper's own is launchd's
//! [`LAUNCHD_PATH`]: Jarvis started from the Dock, Finder or Spotlight.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A program the helper probes and runs: Git too. Not `domain::tools::Tool`, the tools Jarvis
/// installs and signs in (user-flow P5), which has no Git.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ProbedTool {
    /// The Claude Code CLI.
    Claude,
    /// The GitHub CLI.
    Gh,
    /// Git.
    Git,
}

impl ProbedTool {
    /// The name the controller uses for it, which is also `argv[0]` of an `exec`.
    #[must_use]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Gh => "gh",
            Self::Git => "git",
        }
    }

    /// Its file name in a `PATH` folder: the name, with `.exe` on Windows.
    #[must_use]
    fn file_name(self) -> &'static str {
        match (self, cfg!(windows)) {
            (Self::Claude, false) => "claude",
            (Self::Claude, true) => "claude.exe",
            (Self::Gh, false) => "gh",
            (Self::Gh, true) => "gh.exe",
            (Self::Git, false) => "git",
            (Self::Git, true) => "git.exe",
        }
    }
}

/// The host's path settings for the tools; `git` has none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolOverrides {
    /// The `claude` to use instead of the one on `PATH`.
    pub claude: Option<PathBuf>,
    /// The `gh` to use instead of the one on `PATH`.
    pub gh: Option<PathBuf>,
}

/// The helper's `claude` config folder: `$CLAUDE_CONFIG_DIR` (`config_dir_var`, when set)
/// else `<home>/.claude`; none without either.
#[must_use]
pub(crate) fn config_dir(config_dir_var: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    config_dir_var
        .map(Path::to_path_buf)
        .or_else(|| home.map(|home| home.join(".claude")))
}

/// `$CLAUDE_CONFIG_DIR`, when it is set and not empty.
#[must_use]
pub(crate) fn config_dir_var() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// The `PATH` launchd gives an app started from the Dock, Finder or Spotlight: the system's
/// folders only, none of Homebrew's or a version manager's (issue #24).
pub(crate) const LAUNCHD_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// Whether `own`, the helper's own `PATH`, is launchd's [`LAUNCHD_PATH`] (issue #24): Jarvis
/// started without the user's shell's `PATH`. Exactly that value: a terminal's start, or a
/// profile's, adds a folder to it.
#[must_use]
pub(crate) fn started_without_shell_path(own: &OsStr) -> bool {
    own == LAUNCHD_PATH
}

/// The variables that hold an API key the agent tool would use over the user's plan (D16).
const API_KEY_VARS: [&str; 2] = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"];

/// Whether an API key is set (D16): one of [`API_KEY_VARS`] is set and not empty in the
/// environment `var` reads. Only the flag leaves the helper, never the value.
#[must_use]
pub(crate) fn api_key_set(var: impl Fn(&str) -> Option<OsString>) -> bool {
    API_KEY_VARS
        .iter()
        .any(|name| var(name).is_some_and(|value| !value.is_empty()))
}

/// Where `tool` is looked for, in order: its override, then each folder of `path_var`
/// (without those under `/mnt` when `in_wsl`).
#[must_use]
fn candidates(
    tool: ProbedTool,
    path_var: &OsStr,
    overrides: &ToolOverrides,
    in_wsl: bool,
) -> Vec<PathBuf> {
    let file_name = tool.file_name();
    let overridden = match tool {
        ProbedTool::Claude => overrides.claude.clone(),
        ProbedTool::Gh => overrides.gh.clone(),
        ProbedTool::Git => None,
    };
    let on_path = searched_folders(path_var, in_wsl)
        .into_iter()
        .map(|dir| dir.join(file_name));
    overridden.into_iter().chain(on_path).collect()
}

/// `path_var` with `<home>/.local/bin` after its folders when none of them is it (C4): where an
/// install from Jarvis puts `claude` and `gh`. Without a home it is `path_var` as it is.
#[must_use]
pub(crate) fn with_local_bin(path_var: &OsStr, home: Option<&Path>) -> OsString {
    let Some(local_bin) = home.map(|home| home.join(".local").join("bin")) else {
        return path_var.to_owned();
    };
    let mut folders: Vec<PathBuf> = std::env::split_paths(path_var).collect();
    if folders.contains(&local_bin) {
        return path_var.to_owned();
    }
    folders.retain(|folder| !folder.as_os_str().is_empty());
    folders.push(local_bin);
    std::env::join_paths(folders).unwrap_or_else(|_| path_var.to_owned())
}

/// The folders of `path_var` a tool is looked for in, in order: the absolute ones (an empty
/// or relative entry would depend on the helper's working folder), without those under
/// `/mnt` when `in_wsl`.
#[must_use]
pub(crate) fn searched_folders(path_var: &OsStr, in_wsl: bool) -> Vec<PathBuf> {
    std::env::split_paths(path_var)
        .filter(|dir| dir.is_absolute())
        .filter(|dir| !(in_wsl && dir.starts_with("/mnt")))
        .collect()
}

/// The first place `tool` is looked for that holds an executable file: its override, then
/// each folder of `path_var` (without those under `/mnt` when `in_wsl`).
#[must_use]
pub(crate) fn find_tool(
    tool: ProbedTool,
    path_var: &OsStr,
    overrides: &ToolOverrides,
    in_wsl: bool,
) -> Option<PathBuf> {
    candidates(tool, path_var, overrides, in_wsl)
        .into_iter()
        .find(|candidate| is_executable(candidate))
}

/// A file (followed through symlinks) with an execute bit.
#[cfg(unix)]
pub(crate) fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

/// A file; on Windows its `.exe` name is what makes it executable.
#[cfg(not(unix))]
pub(crate) fn is_executable(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::ffi::OsString;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    use super::{
        ProbedTool, ToolOverrides, api_key_set, candidates, config_dir, find_tool,
        searched_folders, started_without_shell_path, with_local_bin,
    };

    /// Issue #24: launchd's `PATH` exactly is a start from the Dock; one folder more is not.
    #[test]
    fn launchds_own_path_is_a_start_without_the_shells_path() {
        assert!(started_without_shell_path(
            "/usr/bin:/bin:/usr/sbin:/sbin".as_ref()
        ));
        for other in [
            "/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin",
            "/usr/bin:/bin",
            "",
        ] {
            assert!(!started_without_shell_path(other.as_ref()), "{other}");
        }
    }

    /// C4: the probe after an install finds the tool in `~/.local/bin` while `PATH` lacks it,
    /// after `PATH`'s own folders; a `PATH` that holds it already is kept as it is.
    #[test]
    fn the_probe_searches_local_bin_when_the_path_lacks_it() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let installed = tool_in(&home.join(".local/bin"), "gh", 0o755);
        let path_var = path_of(&[&temp.path().join("bin")]);

        assert_eq!(
            find_tool(ProbedTool::Gh, &path_var, &ToolOverrides::default(), false),
            None
        );
        let searched = with_local_bin(&path_var, Some(&home));
        assert_eq!(
            searched_folders(&searched, false),
            vec![temp.path().join("bin"), home.join(".local/bin")]
        );
        assert_eq!(
            find_tool(ProbedTool::Gh, &searched, &ToolOverrides::default(), false),
            Some(installed)
        );
        let holding = path_of(&[&home.join(".local/bin"), &temp.path().join("bin")]);
        assert_eq!(with_local_bin(&holding, Some(&home)), holding);
        assert_eq!(with_local_bin(&path_var, None), path_var);
    }

    /// D16: either variable set, and not empty, is an API key; the flag is all that is read.
    #[test]
    fn the_probe_says_an_api_key_is_set_and_never_its_value() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| OsString::from(value))
            }
        };
        assert!(!api_key_set(env(&[])));
        assert!(!api_key_set(env(&[("ANTHROPIC_API_KEY", "")])));
        assert!(api_key_set(env(&[("ANTHROPIC_API_KEY", "sk-ant-FAKE")])));
        assert!(api_key_set(env(&[("ANTHROPIC_AUTH_TOKEN", "FAKE")])));
        assert!(!api_key_set(env(&[("OPENAI_API_KEY", "FAKE")])));
    }

    #[test]
    fn the_config_dir_is_the_variable_else_home_claude() {
        let home = Some(Path::new("/home/reviewer-a"));
        assert_eq!(
            config_dir(Some(Path::new("/srv/claude")), home),
            Some(PathBuf::from("/srv/claude"))
        );
        assert_eq!(
            config_dir(None, home),
            Some(PathBuf::from("/home/reviewer-a/.claude"))
        );
        assert_eq!(config_dir(None, None), None);
    }

    fn tool_in(dir: &Path, name: &str, mode: u32) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        fs::write(&path, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        path
    }

    fn path_of(dirs: &[&Path]) -> OsString {
        std::env::join_paths(dirs).unwrap()
    }

    #[test]
    fn find_tool_skips_mnt_entries_in_wsl() {
        let temp = tempfile::tempdir().unwrap();
        let linux = tool_in(&temp.path().join("bin"), "claude", 0o755);
        let windows = Path::new("/mnt/c/Users/reviewer-a/.local/bin");
        let path_var = path_of(&[windows, Path::new("/mnt"), &temp.path().join("bin")]);
        let none = ToolOverrides::default();

        assert_eq!(
            candidates(ProbedTool::Claude, &path_var, &none, true),
            vec![linux.clone()]
        );
        assert_eq!(
            candidates(ProbedTool::Claude, &path_var, &none, false),
            vec![
                windows.join("claude"),
                PathBuf::from("/mnt/claude"),
                linux.clone()
            ]
        );
        assert_eq!(
            find_tool(ProbedTool::Claude, &path_var, &none, true),
            Some(linux)
        );
        assert_eq!(
            searched_folders(&path_var, true),
            vec![temp.path().join("bin")]
        );
        assert_eq!(searched_folders(&path_var, false).len(), 3);
    }

    #[test]
    fn an_executable_override_wins_and_a_missing_one_falls_back_to_path() {
        let temp = tempfile::tempdir().unwrap();
        let on_path = tool_in(&temp.path().join("bin"), "gh", 0o755);
        let chosen = tool_in(&temp.path().join("chosen"), "gh", 0o755);
        let path_var = path_of(&[&temp.path().join("bin")]);
        let overriding = |gh: PathBuf| ToolOverrides {
            claude: None,
            gh: Some(gh),
        };

        assert_eq!(
            find_tool(
                ProbedTool::Gh,
                &path_var,
                &overriding(chosen.clone()),
                false
            ),
            Some(chosen)
        );
        assert_eq!(
            find_tool(
                ProbedTool::Gh,
                &path_var,
                &overriding(temp.path().join("missing").join("gh")),
                false
            ),
            Some(on_path.clone())
        );
        assert_eq!(
            find_tool(
                ProbedTool::Gh,
                &path_var,
                &overriding(temp.path().join("chosen")),
                false
            ),
            Some(on_path)
        );
    }

    #[test]
    fn an_override_that_is_not_executable_is_ignored_for_the_one_on_path() {
        let temp = tempfile::tempdir().unwrap();
        let on_path = tool_in(&temp.path().join("bin"), "claude", 0o755);
        let plain = tool_in(&temp.path().join("chosen"), "claude", 0o644);
        let overrides = ToolOverrides {
            claude: Some(plain),
            gh: None,
        };

        assert_eq!(
            find_tool(
                ProbedTool::Claude,
                &path_of(&[&temp.path().join("bin")]),
                &overrides,
                false
            ),
            Some(on_path)
        );
    }

    #[test]
    fn find_tool_passes_over_a_file_that_is_not_executable_and_a_folder() {
        let temp = tempfile::tempdir().unwrap();
        tool_in(&temp.path().join("plain"), "git", 0o644);
        fs::create_dir_all(temp.path().join("folder").join("git")).unwrap();
        let real = tool_in(&temp.path().join("bin"), "git", 0o755);
        let path_var = path_of(&[
            &temp.path().join("plain"),
            &temp.path().join("folder"),
            &temp.path().join("bin"),
        ]);

        assert_eq!(
            find_tool(ProbedTool::Git, &path_var, &ToolOverrides::default(), false),
            Some(real)
        );
    }

    #[test]
    fn find_tool_is_none_when_no_folder_holds_it_and_ignores_empty_and_relative_entries() {
        let temp = tempfile::tempdir().unwrap();
        let path_var = OsString::from(format!(":bin:{}", temp.path().display()));

        assert_eq!(
            candidates(ProbedTool::Git, &path_var, &ToolOverrides::default(), false),
            vec![temp.path().join("git")]
        );
        assert_eq!(
            find_tool(ProbedTool::Git, &path_var, &ToolOverrides::default(), false),
            None
        );
    }
}
