//! The git argv a review item's PR is read with in its clone (the Review desk): one fetch of
//! the PR's head and its base, which the quick read and the deep review share, and the diff at
//! the head oid Jarvis read. The work layer puts the hardened git settings in front (no hook, no
//! fsmonitor, the session lock's git settings).
//!
//! The PR's head goes to `refs/jarvis/pr/<n>`, a namespace no remote branch maps to: under
//! `refs/remotes/origin/` a branch named `pr/<n>` would share its name. The diff names the oid,
//! never a ref: a ref moves with a push, and a read must be of the head the quick read is
//! stored for. A base that is no valid branch name (git's `check-ref-format` rules) gets no
//! argv, so a name GitHub gave can never be read as an option or a second refspec. The ref
//! pins the PR's objects from git's gc, so the item's end deletes it ([`drop_work`]).

use super::rules::Work;
use super::{Item, ItemId};

/// The ref the PR's head is fetched into.
#[must_use]
pub(crate) fn pr_head_ref(n: u32) -> String {
    format!("refs/jarvis/pr/{n}")
}

/// The delete of review item `id`'s PR head ref at its end ([`Work::DropPrRef`]); none for an
/// item Start never opened, as only a quick read after Start fetches the ref, and for any other
/// Item.
#[must_use]
pub(crate) fn drop_work(id: &ItemId, item: &Item) -> Option<Work> {
    let review = item.requested_review.as_ref()?;
    review.started.as_ref()?;
    Some(Work::DropPrRef {
        item: id.clone(),
        repo: item.repo_name()?,
        n: item.n.int()?,
    })
}

/// The fetch, after `git`: the PR's head into [`pr_head_ref`] and its base `base` into
/// `refs/remotes/origin/<base>`, both forced (a PR head is pushed over), with no tag and no
/// submodule (a `.gitmodules` of the PR must not choose what is fetched); none for a `base` that
/// is no valid branch name.
#[must_use]
pub(crate) fn fetch_argv(n: u32, base: &str) -> Option<Vec<String>> {
    is_branch_name(base).then(|| {
        vec![
            "fetch".to_owned(),
            "--no-tags".to_owned(),
            "--no-recurse-submodules".to_owned(),
            "origin".to_owned(),
            format!("+refs/pull/{n}/head:{}", pr_head_ref(n)),
            format!("+refs/heads/{base}:refs/remotes/origin/{base}"),
        ]
    })
}

/// The PR's diff, after `git`: from the merge base of `refs/remotes/origin/<base>` and
/// `head_oid` to `head_oid` (`A...B`), with no external diff or text conversion (a repository's
/// `.gitattributes` must not run a program); none for a `head_oid` that is no full oid or a
/// `base` that is no valid branch name.
#[must_use]
pub(crate) fn diff_argv(base: &str, head_oid: &str) -> Option<Vec<String>> {
    let full_oid = head_oid.len() == 40 && head_oid.bytes().all(|byte| byte.is_ascii_hexdigit());
    (full_oid && is_branch_name(base)).then(|| {
        vec![
            "diff".to_owned(),
            "--no-color".to_owned(),
            "--no-ext-diff".to_owned(),
            "--no-textconv".to_owned(),
            format!("refs/remotes/origin/{base}...{head_oid}"),
            "--".to_owned(),
        ]
    })
}

/// [`diff_argv`] for the lines a review thread may name (`deep_review::diff_lines`). Every
/// value the host user's git config could change is pinned: three lines of context, hunks
/// merged only where they touch, the default algorithm, renames found with no limit (a rename
/// read as a new file would admit every line of it; `-l0`, as a small `diff.renameLimit` turns
/// renames off), the `a/` and `b/` prefixes the parse reads, and paths unquoted. Parity with
/// GitHub's hunks is not measured: the margin kept is that only added lines admit a thread.
#[must_use]
pub(crate) fn hunks_argv(base: &str, head_oid: &str) -> Option<Vec<String>> {
    let mut argv = diff_argv(base, head_oid)?;
    let range = argv.len() - 2;
    argv.splice(
        range..range,
        [
            "--unified=3",
            "--inter-hunk-context=0",
            "--diff-algorithm=myers",
            "--find-renames",
            "-l0",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ]
        .map(str::to_owned),
    );
    let mut words = vec!["-c".to_owned(), "core.quotepath=false".to_owned()];
    words.append(&mut argv);
    Some(words)
}

/// Whether `name` is a branch name git takes (`git check-ref-format --branch`'s rules): no
/// empty, `.`-led or `.lock`-ended part, no `..`, `@{`, control character, space or any of
/// `~^:?*[\`, no `/` or `.` at its end, not `@`, and no leading `-` (it would read as an option).
#[must_use]
fn is_branch_name(name: &str) -> bool {
    let bad_char = |c: char| c.is_ascii_control() || " ~^:?*[\\".contains(c);
    !name.is_empty()
        && name != "@"
        && !name.starts_with('-')
        && !name.ends_with('.')
        && !name.contains("..")
        && !name.contains("@{")
        && !name.chars().any(bad_char)
        && name.split('/').all(|part| {
            !part.is_empty() && !part.starts_with('.') && part.strip_suffix(".lock").is_none()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines a thread may name are read with every config value that could widen a hunk
    /// pinned, the range last but the pathspec's `--`.
    #[test]
    fn the_hunks_are_read_with_the_diff_options_pinned() {
        let head = "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5";
        let argv = hunks_argv("main", head).unwrap();

        assert_eq!(argv[..3], ["-c", "core.quotepath=false", "diff"]);
        assert!(argv.contains(&"--unified=3".to_owned()));
        assert!(argv.contains(&"--find-renames".to_owned()));
        assert!(argv.contains(&"-l0".to_owned()));
        assert_eq!(
            argv[argv.len() - 2..],
            [
                format!("refs/remotes/origin/main...{head}"),
                "--".to_owned()
            ]
        );
        assert_eq!(hunks_argv("main", "abc"), None);
    }

    #[test]
    fn the_fetch_takes_the_pr_head_and_its_base() {
        assert_eq!(
            fetch_argv(482, "main").unwrap(),
            [
                "fetch",
                "--no-tags",
                "--no-recurse-submodules",
                "origin",
                "+refs/pull/482/head:refs/jarvis/pr/482",
                "+refs/heads/main:refs/remotes/origin/main",
            ]
        );
    }

    /// A branch named `pr/482` maps to `refs/remotes/origin/pr/482`: the PR head's ref is
    /// outside every remote branch's namespace.
    #[test]
    fn the_pr_head_ref_is_no_branchs() {
        let argv = fetch_argv(482, "pr/482").unwrap();
        let destinations: Vec<&str> = argv
            .iter()
            .filter_map(|arg| arg.split_once(':').map(|(_, to)| to))
            .collect();
        assert_eq!(
            destinations,
            ["refs/jarvis/pr/482", "refs/remotes/origin/pr/482"]
        );
        assert!(!pr_head_ref(482).starts_with("refs/remotes/"));
    }

    #[test]
    fn a_base_that_is_no_branch_name_takes_no_argv() {
        let head = "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5";
        for base in [
            "",
            "-upload-pack=x",
            "main:refs/heads/evil",
            "a..b",
            ".hidden",
            "dir/.hidden",
            "main.lock",
            "main/",
            "main.",
            "a b",
            "a~1",
            "a^",
            "a?",
            "a*",
            "a[b",
            "a\\b",
            "x@{1}",
            "@",
            "a//b",
            "tab\there",
        ] {
            assert_eq!(fetch_argv(482, base), None, "{base:?}");
            assert_eq!(diff_argv(base, head), None, "{base:?}");
        }
        for base in ["main", "release/1.2", "feat/issue-7-x", "v2.x"] {
            assert!(fetch_argv(482, base).is_some(), "{base}");
            assert!(diff_argv(base, head).is_some(), "{base}");
        }
    }

    #[test]
    fn a_short_oid_takes_no_diff() {
        assert_eq!(diff_argv("main", "3f1c9a526f1e"), None);
        assert_eq!(diff_argv("main", "refs/remotes/origin/pr/482"), None);
    }

    #[test]
    fn the_diff_names_the_full_base_ref() {
        let head = "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5";
        let argv = diff_argv("main", head).unwrap();
        assert!(
            argv.contains(&format!("refs/remotes/origin/main...{head}")),
            "{argv:?}"
        );
    }
}
