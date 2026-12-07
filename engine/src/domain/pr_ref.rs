//! The git argv a review item's PR is read with in its clone (the Review desk): one fetch of
//! the PR's head and its base, which the quick read and the deep review share, and the diff at
//! the head oid Jarvis read. The work layer puts the hardened git settings in front (no hook, no
//! fsmonitor, the session lock's git settings).
//!
//! The diff names the oid, never the ref: the ref moves with a push, and a read must be of the
//! head the quick read is stored for. `pub`, though only the work layer (Task 9) calls it: a
//! public item of the library is never dead code, as in `routing`.

/// The fetch, after `git`: the PR's head into `refs/remotes/origin/pr/<n>` and its base
/// `base` into `refs/remotes/origin/<base>`, both forced (a PR head is pushed over), with no tag
/// and no submodule (a `.gitmodules` of the PR must not choose what is fetched).
#[must_use]
pub fn fetch_argv(n: u32, base: &str) -> Vec<String> {
    vec![
        "fetch".to_owned(),
        "--no-tags".to_owned(),
        "--no-recurse-submodules".to_owned(),
        "origin".to_owned(),
        format!("+refs/pull/{n}/head:refs/remotes/origin/pr/{n}"),
        format!("+refs/heads/{base}:refs/remotes/origin/{base}"),
    ]
}

/// The PR's diff, after `git`: from the merge base of `origin/<base>` and `head_oid` to
/// `head_oid` (`A...B`), with no external diff or text conversion (a repository's
/// `.gitattributes` must not run a program); none for a `head_oid` that is no full oid.
#[must_use]
pub fn diff_argv(base: &str, head_oid: &str) -> Option<Vec<String>> {
    let full_oid = head_oid.len() == 40 && head_oid.bytes().all(|byte| byte.is_ascii_hexdigit());
    full_oid.then(|| {
        vec![
            "diff".to_owned(),
            "--no-color".to_owned(),
            "--no-ext-diff".to_owned(),
            "--no-textconv".to_owned(),
            format!("origin/{base}...{head_oid}"),
            "--".to_owned(),
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fetch_takes_the_pr_head_and_its_base() {
        assert_eq!(
            fetch_argv(482, "main"),
            [
                "fetch",
                "--no-tags",
                "--no-recurse-submodules",
                "origin",
                "+refs/pull/482/head:refs/remotes/origin/pr/482",
                "+refs/heads/main:refs/remotes/origin/main",
            ]
        );
    }

    #[test]
    fn a_short_oid_takes_no_diff() {
        assert_eq!(diff_argv("main", "3f1c9a526f1e"), None);
        assert_eq!(diff_argv("main", "refs/remotes/origin/pr/482"), None);
    }
}
