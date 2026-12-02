//! The clone scan.
//!
//! A clone is a folder with a `.git` folder whose `origin` remote is a GitHub repository, at
//! depth 1 or 2 under a root (`root/x`, `root/x/y`). Each folder costs one file read (its
//! `.git/config`) and no git subprocess. Skipped: hidden folders, `node_modules`, worktrees
//! (their `.git` is a file), symlinked folders (a link into a large mount would make the scan
//! crawl), and the inside of a clone.
//!
//! `fixtures/port-cases/clones.json` holds the remote cases.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::domain::RepoName;

/// The folders under the home folder the scan searches, in its order; `""` is the home
/// folder itself.
const DEFAULT_ROOTS: [&str; 12] = [
    "Repositories",
    "repositories",
    "repos",
    "code",
    "src",
    "dev",
    "projects",
    "Projects",
    "workspace",
    "git",
    "github",
    "",
];

/// Folder names never searched, besides hidden ones.
const SKIPPED: [&str; 1] = ["node_modules"];

/// `githubRepoOf`'s pattern. The owner and name classes are spelled out in ASCII because
/// JavaScript's `\w` is ASCII and Rust's is Unicode, and only the literals ignore case, so no
/// Unicode case folding reaches the classes (JavaScript's `i` without `u` folds no non-ASCII
/// letter onto an ASCII one).
#[expect(
    clippy::expect_used,
    reason = "a fixed pattern; the shared port cases compile it on every test run"
)]
static GITHUB_REMOTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i:github\.com)[:/]([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+?)(?:(?i:\.git))?/?$")
        .expect("a valid pattern")
});

/// One clone the scan found. It crosses the helper protocol as `{repo, path}`, the path as
/// text (the scan finds only UTF-8 ones).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CloneEntry {
    /// The repository its `origin` remote names.
    pub repo: RepoName,
    /// The clone's folder: the root joined with the folder names, not resolved.
    #[ts(type = "string")]
    pub path: PathBuf,
}

/// A clone folder of the scan, and whether it was there: the controller cannot look at a
/// folder in a WSL distro, so the helper says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CloneRoot {
    /// The folder, as the host's settings name it.
    #[ts(type = "string")]
    pub path: PathBuf,
    /// It exists and is a folder (a symlink to one counts).
    pub found: bool,
}

/// What one scan found: every clone, in scan order, and each root with whether it was there.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CloneScan {
    /// Every clone under the roots, in scan order.
    pub clones: Vec<CloneEntry>,
    /// The roots, in the order asked.
    pub roots: Vec<CloneRoot>,
}

/// [`scan`] of `roots`, with each root and whether it is a folder. A host with no clone folders
/// set has none yet: `roots` empty scans the usual folders of `home`, this host's own, which only
/// the helper can look at (a new `ssh` or `wsl` host); no home scans nothing.
#[must_use]
pub(crate) fn scan_roots(roots: &[PathBuf], home: Option<&Path>) -> CloneScan {
    let usual;
    let roots = if roots.is_empty() {
        usual = home.map(default_roots).unwrap_or_default();
        &usual
    } else {
        roots
    };
    CloneScan {
        clones: scan(roots),
        roots: roots
            .iter()
            .map(|root| CloneRoot {
                path: root.clone(),
                found: root.is_dir(),
            })
            .collect(),
    }
}

/// The repository the clone at `dir` belongs to: the GitHub repository its `.git/config`'s
/// `origin` names, read as [`scan`] reads it. `None` when `dir` holds no such config.
#[must_use]
pub(crate) fn repo_at(dir: &Path) -> Option<RepoName> {
    let bytes = fs::read(dir.join(".git").join("config")).ok()?;
    origin_of(&String::from_utf8_lossy(&bytes)).and_then(repo_of_url)
}

/// Every clone under `roots`, in root order, each folder's entries in byte order of their
/// names (the order Node's `readdirSync` gives), a depth-1 folder before its depth-2 ones.
///
/// A root that is missing, a file or a symlink loop adds nothing. A folder reached twice (a
/// root inside another, or the same root twice) is scanned once. A clone whose path is not
/// UTF-8 is skipped (logged at debug), since the helper's replies carry paths as text.
#[must_use]
fn scan(roots: &[PathBuf]) -> Vec<CloneEntry> {
    let mut scan = Scan::default();
    for root in roots {
        let Ok(real) = root.canonicalize() else {
            continue;
        };
        scan.seen.insert(real);
        for child in subdirectories(root) {
            scan.visit(&child, 1);
        }
    }
    scan.clones
}

#[derive(Default)]
struct Scan {
    /// The real paths of the roots and folders visited so far.
    seen: HashSet<PathBuf>,
    clones: Vec<CloneEntry>,
}

impl Scan {
    fn visit(&mut self, dir: &Path, depth: u8) {
        let Ok(real) = dir.canonicalize() else {
            return;
        };
        if !self.seen.insert(real) {
            return;
        }
        if let Ok(bytes) = fs::read(dir.join(".git").join("config")) {
            // A clone is a leaf, whatever its remote: its inside is never searched.
            if dir.to_str().is_none() {
                // The helper's replies carry paths as text, so such a clone cannot be named.
                tracing::debug!(path = %dir.display(), "clone skipped: its path is not UTF-8");
                return;
            }
            if let Some(repo) = origin_of(&String::from_utf8_lossy(&bytes)).and_then(repo_of_url) {
                self.clones.push(CloneEntry {
                    repo,
                    path: dir.to_path_buf(),
                });
            }
            return;
        }
        // A `.git` without a config (a worktree's `.git` file) is a leaf too.
        if depth < 2 && !dir.join(".git").exists() {
            for child in subdirectories(dir) {
                self.visit(&child, depth + 1);
            }
        }
    }
}

/// The folders directly in `dir` that are searched: not symlinks, not hidden, not
/// [`SKIPPED`], in byte order of their names. Unreadable entries and folders are skipped.
fn subdirectories(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<_> = entries
        .filter_map(Result::ok)
        // `DirEntry::file_type` does not follow a symlink, so a symlinked folder is no folder.
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.file_name())
        .filter(|name| {
            !name.as_encoded_bytes().starts_with(b".")
                && !SKIPPED.iter().any(|skipped| name == *skipped)
        })
        .collect();
    names.sort();
    names.into_iter().map(|name| dir.join(name)).collect()
}

/// The usual clone folders under `home` that exist, in the order of `DEFAULT_ROOTS`; the last
/// is `home` itself.
///
/// A folder reached under two names (`Repositories` and `repositories` on a case-insensitive
/// file system, or a link) is listed once, under the first name.
#[must_use]
pub fn default_roots(home: &Path) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    DEFAULT_ROOTS
        .iter()
        // `Path::join("")` would add a trailing separator; `""` stands for `home` itself.
        .map(|name| {
            if name.is_empty() {
                home.to_path_buf()
            } else {
                home.join(name)
            }
        })
        // A missing root has no identity and is dropped, as `exists` would drop it.
        .filter(|root| folder_id(root).is_some_and(|id| seen.insert(id)))
        .collect()
}

/// The identity `folder_id` gives a folder.
#[cfg(unix)]
type FolderId = (u64, u64);
#[cfg(not(unix))]
type FolderId = PathBuf;

/// What makes two paths one folder (or file), following links; `None` when it is missing.
///
/// On Unix the device and inode, exact on any file system: Linux's `realpath` keeps the
/// spelling given, so `canonicalize` would tell `Repositories` from `repositories` on drvfs or
/// ext4 casefold. Elsewhere (Windows) the canonical path, which `GetFinalPathNameByHandleW`
/// spells as stored.
fn folder_id(path: &Path) -> Option<FolderId> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(path)
            .ok()
            .map(|metadata| (metadata.dev(), metadata.ino()))
    }
    #[cfg(not(unix))]
    {
        fs::canonicalize(path).ok()
    }
}

/// The url of the `origin` remote in a git config, not of any other remote: the first `url`
/// line under the first `[remote "origin"]` header that has one.
#[must_use]
fn origin_of(config: &str) -> Option<&str> {
    let mut in_origin = false;
    for line in config.lines() {
        let text = line.trim_matches(is_js_space);
        if text.starts_with('[') {
            in_origin = is_origin_header(text);
            continue;
        }
        if in_origin && let Some(url) = url_value(text) {
            return Some(url);
        }
    }
    None
}

/// `^\[remote\s+"origin"\]$`.
fn is_origin_header(text: &str) -> bool {
    text.strip_prefix("[remote")
        .filter(|rest| rest.starts_with(is_js_space))
        .is_some_and(|rest| rest.trim_start_matches(is_js_space) == "\"origin\"]")
}

/// The value of `^url\s*=\s*(.+)$`, trimmed; `.` stops at the line terminators JavaScript
/// knows, so a value holding one is no match.
fn url_value(text: &str) -> Option<&str> {
    let value = text
        .strip_prefix("url")?
        .trim_start_matches(is_js_space)
        .strip_prefix('=')?
        .trim_matches(is_js_space);
    let one_line = !value.contains(['\r', '\u{2028}', '\u{2029}']);
    (!value.is_empty() && one_line).then_some(value)
}

/// JavaScript's `\s` and `trim()`: Unicode white space without U+0085, plus the BOM.
fn is_js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// `owner/name` of a GitHub remote url (`https://`, `ssh://` or `git@`, with or without
/// `.git`), else `None`. The text keeps its case.
#[must_use]
pub fn repo_of_url(url: &str) -> Option<RepoName> {
    let found = GITHUB_REMOTE.captures(url)?;
    RepoName::new(format!("{}/{}", &found[1], &found[2])).ok()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use serde::Deserialize;

    use super::{
        CloneEntry, CloneRoot, CloneScan, default_roots, folder_id, origin_of, repo_of_url, scan,
        scan_roots,
    };
    use crate::domain::RepoName;

    #[derive(Deserialize)]
    struct Cases {
        origins: Vec<OriginCase>,
        urls: Vec<UrlCase>,
    }

    #[derive(Deserialize)]
    struct OriginCase {
        config: String,
        origin: Option<String>,
    }

    #[derive(Deserialize)]
    struct UrlCase {
        url: String,
        repo: Option<String>,
    }

    fn cases() -> Cases {
        serde_json::from_str(include_str!("../../../fixtures/port-cases/clones.json")).unwrap()
    }

    fn clone(dir: &Path, url: &str) {
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::write(
            dir.join(".git").join("config"),
            format!(
                "[core]\n\tbare = false\n[remote \"origin\"]\n\turl = {url}\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n"
            ),
        )
        .unwrap();
    }

    fn entry(repo: &str, path: PathBuf) -> CloneEntry {
        CloneEntry {
            repo: RepoName::new(repo).unwrap(),
            path,
        }
    }

    #[test]
    fn origin_of_reads_each_shared_case_as_clones_mjs_does() {
        for case in cases().origins {
            assert_eq!(
                origin_of(&case.config),
                case.origin.as_deref(),
                "{:?}",
                case.config
            );
        }
    }

    #[test]
    fn repo_of_url_reads_each_shared_case_as_clones_mjs_does() {
        for case in cases().urls {
            assert_eq!(
                repo_of_url(&case.url).as_ref().map(RepoName::as_str),
                case.repo.as_deref(),
                "{:?}",
                case.url
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn scan_finds_depth_one_and_two_and_skips_hidden_node_modules_worktrees_symlinks_and_inside_a_clone()
     {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        clone(&root.join("demo"), "https://github.com/acme/demo.git");
        clone(
            &root.join("demo").join("vendored"),
            "https://github.com/acme/vendored",
        );
        clone(
            &root.join("Personal").join("jarvis-hud"),
            "git@github.com:Globex/jarvis-hud.git",
        );
        clone(
            &root.join("group").join("zeta"),
            "https://github.com/acme/zeta",
        );
        clone(
            &root.join("group").join("alpha"),
            "https://github.com/acme/alpha",
        );
        fs::create_dir(root.join("demo-worktree")).unwrap();
        fs::write(
            root.join("demo-worktree").join(".git"),
            "gitdir: ../demo/.git/worktrees/x\n",
        )
        .unwrap();
        clone(
            &root.join("demo-worktree").join("inner"),
            "https://github.com/acme/inner",
        );
        fs::create_dir_all(root.join("fork").join(".git")).unwrap();
        fs::write(
            root.join("fork").join(".git").join("config"),
            "[remote \"origin\"]\n\turl = git@github.com:globex/tool.git\n[remote \"upstream\"]\n\turl = git@github.com:acme/tool.git\n",
        )
        .unwrap();
        clone(
            &root.join(".cache").join("other"),
            "https://github.com/acme/hidden",
        );
        clone(
            &root.join("node_modules").join("pkg"),
            "https://github.com/acme/pkg",
        );
        clone(
            &root.join("a").join("b").join("c"),
            "https://github.com/acme/deep",
        );
        clone(&root.join("gitlab"), "https://gitlab.com/acme/demo.git");
        clone(
            &root.join("gitlab").join("inner"),
            "https://github.com/acme/under-gitlab",
        );
        std::os::unix::fs::symlink(root.join("Personal"), root.join("linked")).unwrap();
        std::os::unix::fs::symlink(root.join("demo"), root.join("group").join("demo-link"))
            .unwrap();
        // Links to clones outside every root: only following a symlink could reach them.
        let outside = tempfile::tempdir().unwrap();
        clone(
            &outside.path().join("elsewhere"),
            "https://github.com/acme/elsewhere",
        );
        clone(
            &outside.path().join("folder").join("nested"),
            "https://github.com/acme/nested",
        );
        std::os::unix::fs::symlink(outside.path().join("elsewhere"), root.join("elsewhere"))
            .unwrap();
        std::os::unix::fs::symlink(outside.path().join("folder"), root.join("folder")).unwrap();

        assert_eq!(
            scan(&[root.to_path_buf()]),
            vec![
                entry(
                    "Globex/jarvis-hud",
                    root.join("Personal").join("jarvis-hud")
                ),
                entry("acme/demo", root.join("demo")),
                entry("globex/tool", root.join("fork")),
                entry("acme/alpha", root.join("group").join("alpha")),
                entry("acme/zeta", root.join("group").join("zeta")),
            ]
        );
    }

    #[test]
    fn scan_lists_the_first_roots_clones_first_and_a_root_inside_another_once() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        clone(&first.path().join("demo"), "git@github.com:acme/demo");
        clone(&second.path().join("demo"), "https://github.com/acme/demo");
        clone(
            &second.path().join("group").join("tool"),
            "https://github.com/globex/tool",
        );

        assert_eq!(
            scan(&[
                first.path().to_path_buf(),
                second.path().to_path_buf(),
                second.path().join("group"),
                second.path().to_path_buf(),
            ]),
            vec![
                entry("acme/demo", first.path().join("demo")),
                entry("acme/demo", second.path().join("demo")),
                entry("globex/tool", second.path().join("group").join("tool")),
            ]
        );
    }

    // Linux only: APFS refuses a file name that is not UTF-8, so macOS cannot make the folder.
    #[cfg(target_os = "linux")]
    #[test]
    fn scan_skips_a_clone_whose_path_is_not_utf8() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        clone(
            &root.join(OsStr::from_bytes(b"caf\xe9")),
            "https://github.com/acme/latin1",
        );
        clone(&root.join("demo"), "https://github.com/acme/demo");

        assert_eq!(
            scan(&[root.to_path_buf()]),
            vec![entry("acme/demo", root.join("demo"))]
        );
    }

    #[test]
    fn scan_of_a_missing_root_or_a_file_root_is_empty() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("notes.txt");
        fs::write(&file, "not a folder").unwrap();

        assert_eq!(scan(&[temp.path().join("missing"), file]), vec![]);
    }

    #[test]
    fn a_scan_reports_each_root_found_only_when_it_is_a_folder() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("notes.txt");
        fs::write(&file, "not a folder").unwrap();
        let root = temp.path().join("root");
        clone(&root.join("demo"), "https://github.com/acme/demo");
        let missing = temp.path().join("missing");

        let found = scan_roots(&[missing.clone(), file.clone(), root.clone()], None);
        assert_eq!(found.clones, vec![entry("acme/demo", root.join("demo"))]);
        assert_eq!(
            found.roots,
            vec![
                CloneRoot {
                    path: missing,
                    found: false
                },
                CloneRoot {
                    path: file,
                    found: false
                },
                CloneRoot {
                    path: root,
                    found: true
                },
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn scan_of_a_symlink_loop_root_ends() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("root");
        clone(&root.join("demo"), "https://github.com/acme/demo");
        std::os::unix::fs::symlink(&root, root.join("again")).unwrap();
        std::os::unix::fs::symlink(&root, root.join("demo").join("back")).unwrap();
        let looped = temp.path().join("looped");
        std::os::unix::fs::symlink(&looped, &looped).unwrap();

        assert_eq!(
            scan(&[looped, root.clone()]),
            vec![entry("acme/demo", root.join("demo"))]
        );
    }

    /// Whether the file system under `dir` tells `X` from `x`.
    fn is_case_sensitive(dir: &Path) -> bool {
        fs::create_dir(dir.join("X")).unwrap();
        let sensitive = !dir.join("x").exists();
        fs::remove_dir(dir.join("X")).unwrap();
        sensitive
    }

    /// Fails when two roots are one folder, by the identity `default_roots` uses.
    fn assert_each_folder_once(roots: &[PathBuf]) {
        let mut seen = std::collections::HashSet::new();
        for root in roots {
            assert!(
                seen.insert(folder_id(root).unwrap()),
                "{} is an earlier root's folder: {roots:?}",
                root.display()
            );
        }
    }

    // On a case-insensitive file system (Windows, macOS by default) `repositories` exists too
    // and is the `Repositories` folder, so it must not be listed again.
    #[test]
    fn no_roots_scan_the_usual_folders_of_the_home_and_name_them() {
        let home = tempfile::tempdir().unwrap();
        let repositories = home.path().join("Repositories");
        fs::create_dir_all(repositories.join("demo/.git")).unwrap();
        fs::write(
            repositories.join("demo/.git/config"),
            "[remote \"origin\"]\n\turl = git@github.com:acme/demo.git\n",
        )
        .unwrap();

        let found = scan_roots(&[], Some(home.path()));
        assert_eq!(
            found
                .clones
                .iter()
                .map(|clone| clone.path.clone())
                .collect::<Vec<_>>(),
            [repositories.join("demo")]
        );
        assert_eq!(
            found.roots,
            [
                CloneRoot {
                    path: repositories,
                    found: true
                },
                CloneRoot {
                    path: home.path().to_path_buf(),
                    found: true
                },
            ]
        );
    }

    #[test]
    fn no_roots_and_no_home_scan_nothing() {
        assert_eq!(scan_roots(&[], None), CloneScan::default());
    }

    #[test]
    fn a_root_named_keeps_the_scan_to_it_whatever_the_home_holds() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path().join("Repositories/demo/.git")).unwrap();
        fs::write(
            home.path().join("Repositories/demo/.git/config"),
            "[remote \"origin\"]\n\turl = git@github.com:acme/demo.git\n",
        )
        .unwrap();
        let root = home.path().join("elsewhere");
        fs::create_dir_all(&root).unwrap();

        let found = scan_roots(std::slice::from_ref(&root), Some(home.path()));
        assert_eq!(found.clones, []);
        assert_eq!(
            found.roots,
            [CloneRoot {
                path: root,
                found: true
            }]
        );
    }

    #[test]
    fn default_roots_are_the_usual_folders_that_exist_then_home_itself() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join("code")).unwrap();
        fs::create_dir(home.path().join("Repositories")).unwrap();
        fs::write(home.path().join("dev"), "a file").unwrap();

        let roots = default_roots(home.path());

        assert_each_folder_once(&roots);
        assert_eq!(
            roots,
            vec![
                home.path().join("Repositories"),
                home.path().join("code"),
                home.path().join("dev"),
                home.path().to_path_buf(),
            ]
        );
    }

    #[test]
    fn default_roots_on_a_case_sensitive_file_system_list_two_spellings_as_two_folders() {
        let home = tempfile::tempdir().unwrap();
        if !is_case_sensitive(home.path()) {
            return;
        }
        fs::create_dir(home.path().join("Repositories")).unwrap();
        fs::create_dir(home.path().join("repositories")).unwrap();

        assert_eq!(
            default_roots(home.path()),
            vec![
                home.path().join("Repositories"),
                home.path().join("repositories"),
                home.path().to_path_buf(),
            ]
        );
    }

    /// A fresh folder on a case-insensitive file system, if one is reachable: the temporary
    /// folder (Windows, macOS by default), else on Linux a Windows drive's (`/mnt/c` in WSL).
    fn case_insensitive_folder() -> Option<tempfile::TempDir> {
        let mut candidates = vec![std::env::temp_dir()];
        if cfg!(target_os = "linux")
            && let Ok(users) = fs::read_dir("/mnt/c/Users")
        {
            let mut temps: Vec<PathBuf> = users
                .flatten()
                .map(|user| user.path().join("AppData").join("Local").join("Temp"))
                .collect();
            temps.sort();
            candidates.extend(temps);
        }
        candidates
            .into_iter()
            .filter_map(|dir| tempfile::tempdir_in(dir).ok())
            .find(|folder| !is_case_sensitive(folder.path()))
    }

    #[test]
    fn default_roots_on_a_case_insensitive_file_system_list_two_spellings_once() {
        let Some(home) = case_insensitive_folder() else {
            eprintln!("skipped: no case-insensitive folder is reachable here");
            return;
        };
        fs::create_dir(home.path().join("Repositories")).unwrap();
        assert!(home.path().join("repositories").exists());

        let roots = default_roots(home.path());

        assert_each_folder_once(&roots);
        assert_eq!(
            roots,
            vec![home.path().join("Repositories"), home.path().to_path_buf()]
        );
    }

    // A link, not a second spelling: a case-insensitive file system would refuse
    // `repositories` beside `Repositories`.
    #[cfg(unix)]
    #[test]
    fn default_roots_list_a_folder_reached_under_two_names_once_under_the_first() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join("Repositories")).unwrap();
        std::os::unix::fs::symlink(home.path().join("Repositories"), home.path().join("code"))
            .unwrap();

        let roots = default_roots(home.path());

        assert_each_folder_once(&roots);
        assert_eq!(
            roots,
            vec![home.path().join("Repositories"), home.path().to_path_buf()]
        );
    }

    #[test]
    fn default_roots_of_a_missing_home_are_empty() {
        let home = tempfile::tempdir().unwrap();

        assert_eq!(
            default_roots(&home.path().join("gone")),
            Vec::<PathBuf>::new()
        );
    }
}
