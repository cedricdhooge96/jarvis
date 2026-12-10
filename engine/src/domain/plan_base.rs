//! The code a plan is written and reviewed on (issue #91): the repository's default branch at
//! one commit Jarvis fetched, never the user's checkout, which may be on a branch of other work
//! or behind the default branch.
//!
//! Before a planner starts, the run side (`work::plan_base`) fetches the default branch (its
//! name GitHub's) into the clone's `origin/<branch>`, reads its commit ([`commit_argv`]) and pins
//! the planner's worktree (`<clone>/.claude/worktrees/gh-<n>-plan`, the one `claude --worktree`
//! takes, claim 8) at it: [`add_argv`] when it is not there, else [`move_argv`]. The plan
//! reviewer runs in that same worktree and reads its commit from its `HEAD` ([`HEAD_ARGV`]), with
//! no fetch of its own: only a planner start moves the pin, so the plan and its review name the
//! same commit ([`PlanBase::sentence`]). A reviewer that finds no pinned worktree (a plan stored
//! before this rule) pins one first.
//!
//! The Worker's worktree on the Item's own branch (issue #89): when the Setup's branch name
//! pattern named the branch, Jarvis makes the worktree before the Worker's start, the same way:
//! on that branch when the clone has it already (an earlier try, [`branch_list_argv`]), else on a new
//! branch at the fetched default branch's commit ([`worktree_on_argv`]). `claude --worktree`
//! then takes the worktree as it is, so the Worker commits on the branch the PR is opened from.

use std::path::Path;

use super::rating::is_branch_name;
use super::worker::WorkerName;

/// The commit a plan is written and reviewed on: the default branch's name and its full oid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlanBase {
    /// The repository's default branch, as GitHub names it.
    pub branch: String,
    /// The commit `origin/<branch>` named once fetched: a full oid.
    pub commit: String,
}

impl PlanBase {
    /// The base of `branch` at `read` (a [`commit_argv`] or [`HEAD_ARGV`] output); none when
    /// `branch` is no branch name or `read` is no full oid.
    #[must_use]
    pub(crate) fn of(branch: &str, read: &str) -> Option<PlanBase> {
        let commit = read.trim();
        (is_branch_name(branch) && is_full_oid(commit)).then(|| PlanBase {
            branch: branch.to_owned(),
            commit: commit.to_owned(),
        })
    }

    /// What the planner and the reviewer are told of the code they read, the same words in
    /// both prompts: `You read <branch> at <commit>`.
    #[must_use]
    pub(crate) fn sentence(&self) -> String {
        format!("You read {} at {}", self.branch, self.commit)
    }
}

/// `git rev-parse --verify --quiet refs/remotes/origin/<branch>^{commit}`, run in the clone
/// after the fetch: the default branch's commit. None for a `branch` that is no branch name.
#[must_use]
pub(crate) fn commit_argv(branch: &str) -> Option<Vec<String>> {
    is_branch_name(branch).then(|| {
        owned(&["git", "rev-parse", "--verify", "--quiet"])
            .into_iter()
            .chain([format!("refs/remotes/origin/{branch}^{{commit}}")])
            .collect()
    })
}

/// `git rev-parse --verify HEAD`, run in the pinned worktree: the commit the plan was written
/// on.
pub(crate) const HEAD_ARGV: [&str; 4] = ["git", "rev-parse", "--verify", "HEAD"];

/// `git worktree add --force --force -B worktree-<name> <worktree> <commit>`, run in the clone:
/// the worktree `claude --worktree <name>` would make (its branch `worktree-<name>`), at
/// `commit`. The two `--force` take a path a removed worktree left registered, also a locked
/// one (`claude` locks its worktrees).
#[must_use]
pub(crate) fn add_argv(worktree: &Path, name: &WorkerName, commit: &str) -> Vec<String> {
    owned(&[
        "git", "worktree", "add", "--quiet", "--force", "--force", "-B",
    ])
    .into_iter()
    .chain([
        format!("worktree-{name}"),
        worktree.to_string_lossy().into_owned(),
        commit.to_owned(),
    ])
    .collect()
}

/// `git checkout --quiet --force -B worktree-<name> <commit>`, run in the pinned worktree: an
/// earlier planner's worktree moved to `commit`. The planner changes nothing, so `--force`
/// drops nothing of the user's.
#[must_use]
pub(crate) fn move_argv(name: &WorkerName, commit: &str) -> Vec<String> {
    owned(&["git", "checkout", "--quiet", "--force", "-B"])
        .into_iter()
        .chain([format!("worktree-{name}"), commit.to_owned()])
        .collect()
}

/// `git clean --quiet --force -d`, run in a worktree [`move_argv`] moved: the untracked files an
/// earlier run left (a check's output) go, so a run at the new commit starts from its tree.
/// Ignored files stay: an install's output is used again.
pub(crate) const CLEAN_ARGV: [&str; 5] = ["git", "clean", "--quiet", "--force", "-d"];

/// `git config --name-only --list`, run in the clone: every config name the user's layers set,
/// read for [`filter_drivers`]. It exits 0 with no filter set, where a `--get-regexp` exits 1.
pub(crate) const CONFIG_NAMES_ARGV: [&str; 4] = ["git", "config", "--name-only", "--list"];

/// The filter drivers a smudge or process program is configured for, of a
/// [`CONFIG_NAMES_ARGV`] listing: `filter.<driver>.smudge` and `filter.<driver>.process`, each
/// driver once.
#[must_use]
pub(crate) fn filter_drivers(names: &str) -> Vec<String> {
    let mut drivers: Vec<String> = Vec::new();
    for name in names.lines().map(str::trim) {
        let driver = name.strip_prefix("filter.").and_then(|rest| {
            rest.strip_suffix(".smudge")
                .or_else(|| rest.strip_suffix(".process"))
        });
        if let Some(driver) = driver.filter(|driver| !driver.is_empty())
            && !drivers.iter().any(|known| known == driver)
        {
            drivers.push(driver.to_owned());
        }
    }
    drivers
}

/// `argv` (a `git` checkout: [`add_argv`], [`move_argv`]) of a head whose author Jarvis does not
/// know: no filter driver of `drivers` runs (a `.gitattributes` in the head picks which driver
/// runs on its files, and the driver's program runs with the user's credentials; for LFS the
/// head's `.lfsconfig` would also pick the server it reaches), and each symlink becomes a small
/// file that holds its target (a reviewer that reads a file must not reach a key or a
/// credential of the user's through it).
#[must_use]
pub(crate) fn untrusted_checkout(argv: Vec<String>, drivers: &[String]) -> Vec<String> {
    let mut words = argv.into_iter();
    let program = words.next();
    let mut settings = vec!["core.symlinks=false".to_owned()];
    for driver in drivers {
        settings.push(format!("filter.{driver}.smudge="));
        settings.push(format!("filter.{driver}.process="));
        settings.push(format!("filter.{driver}.required=false"));
    }
    program
        .into_iter()
        .chain(
            settings
                .into_iter()
                .flat_map(|setting| ["-c".to_owned(), setting]),
        )
        .chain(words)
        .collect()
}

/// The environment of an [`untrusted_checkout`]: Git LFS skips its download even where a
/// driver of a name [`filter_drivers`] did not list runs it.
pub(crate) const UNTRUSTED_ENV: [(&str, &str); 1] = [("GIT_LFS_SKIP_SMUDGE", "1")];

/// `git worktree remove --force --force <worktree>`, run in the clone: a worktree an untrusted
/// head goes into is made afresh, as a checkout over an earlier one keeps each unchanged file as
/// it was (a symlink stays a symlink).
#[must_use]
pub(crate) fn remove_argv(worktree: &Path) -> Vec<String> {
    owned(&["git", "worktree", "remove", "--force", "--force"])
        .into_iter()
        .chain([worktree.to_string_lossy().into_owned()])
        .collect()
}

/// `git branch --list <branch>`, run in the clone: the branch's line when the clone has it,
/// nothing when not. `branch` is a branch name (`branch_name::fill`), so no glob and no flag.
#[must_use]
pub(crate) fn branch_list_argv(branch: &str) -> Vec<String> {
    owned(&["git", "branch", "--list"])
        .into_iter()
        .chain([branch.to_owned()])
        .collect()
}

/// `git worktree add --quiet --force --force <worktree> <branch>`, the clone's branch as it is,
/// or, with `commit`, `git worktree add --quiet --force --force -b <branch> <worktree> <commit>`,
/// a new branch there: run in the clone, the Worker's worktree on the Item's own branch (issue
/// #89). Never `-B`: an earlier try's commits on the branch stay.
#[must_use]
pub(crate) fn worktree_on_argv(worktree: &Path, branch: &str, commit: Option<&str>) -> Vec<String> {
    let mut argv = owned(&["git", "worktree", "add", "--quiet", "--force", "--force"]);
    let path = worktree.to_string_lossy().into_owned();
    match commit {
        Some(commit) => argv.extend(["-b".to_owned(), branch.to_owned(), path, commit.to_owned()]),
        None => argv.extend([path, branch.to_owned()]),
    }
    argv
}

/// The rule both prompts give for a claim the commit does not show (issue #91).
pub(crate) const CANNOT_VERIFY: &str = "When you cannot verify a claim of the plan at this \
     commit (a file, a symbol or a fix it names is not there, or the claim is about work that is \
     not on this branch), write a finding that says you cannot verify it, with the cause.";

/// Whether `text` is a full 40-character hex oid.
fn is_full_oid(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn owned(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{
        PlanBase, add_argv, branch_list_argv, commit_argv, filter_drivers, move_argv, owned,
        untrusted_checkout, worktree_on_argv,
    };
    use crate::domain::worker::WorkerName;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn a_base_is_a_branch_name_and_a_full_commit() {
        let base = PlanBase::of("main", &format!("{COMMIT}\n")).unwrap();
        assert_eq!(base.sentence(), format!("You read main at {COMMIT}"));
        assert_eq!(PlanBase::of("main", "0123456"), None);
        assert_eq!(PlanBase::of("-main", COMMIT), None);
    }

    #[test]
    fn the_commit_is_read_from_the_fetched_remote_branch() {
        assert_eq!(
            commit_argv("main").unwrap(),
            [
                "git",
                "rev-parse",
                "--verify",
                "--quiet",
                "refs/remotes/origin/main^{commit}"
            ]
        );
        assert_eq!(commit_argv("--upload-pack=x"), None);
    }

    /// Issue #89: the Worker's worktree takes the Item's own branch as the clone has it, or a
    /// new one at the fetched commit; never `-B`, which would drop an earlier try's commits.
    #[test]
    fn the_workers_worktree_is_made_on_the_items_own_branch() {
        let worktree = Path::new("/code/demo/.claude/worktrees/gh-17");
        assert_eq!(
            branch_list_argv("feat/17-sort"),
            ["git", "branch", "--list", "feat/17-sort"]
        );
        assert_eq!(
            worktree_on_argv(worktree, "feat/17-sort", Some(COMMIT)),
            [
                "git",
                "worktree",
                "add",
                "--quiet",
                "--force",
                "--force",
                "-b",
                "feat/17-sort",
                "/code/demo/.claude/worktrees/gh-17",
                COMMIT
            ]
        );
        assert_eq!(
            worktree_on_argv(worktree, "feat/17-sort", None),
            [
                "git",
                "worktree",
                "add",
                "--quiet",
                "--force",
                "--force",
                "/code/demo/.claude/worktrees/gh-17",
                "feat/17-sort"
            ]
        );
    }

    #[test]
    fn the_planners_worktree_is_made_or_moved_on_its_own_branch() {
        let name = WorkerName::new("gh-17-plan").unwrap();
        let worktree = Path::new("/code/demo/.claude/worktrees/gh-17-plan");
        assert_eq!(
            add_argv(worktree, &name, COMMIT),
            [
                "git",
                "worktree",
                "add",
                "--quiet",
                "--force",
                "--force",
                "-B",
                "worktree-gh-17-plan",
                "/code/demo/.claude/worktrees/gh-17-plan",
                COMMIT
            ]
        );
        assert_eq!(
            move_argv(&name, COMMIT),
            [
                "git",
                "checkout",
                "--quiet",
                "--force",
                "-B",
                "worktree-gh-17-plan",
                COMMIT
            ]
        );
    }

    /// Task 17b fix round 1: the drivers of a listing are those with a smudge or a process
    /// program, each once, a dotted name kept whole.
    #[test]
    fn the_filter_drivers_are_read_from_the_config_names() {
        let names = "core.bare\nfilter.lfs.smudge\nfilter.lfs.process\nfilter.lfs.clean\nfilter.my.tool.smudge\nfilter.clean-only.clean\n";

        assert_eq!(filter_drivers(names), ["lfs", "my.tool"]);
    }

    /// Task 17b fix round 1: an untrusted head's checkout turns off each driver and the
    /// symlinks, before the checkout's own words.
    #[test]
    fn an_untrusted_checkout_runs_no_driver_and_makes_no_symlink() {
        let argv = owned(&["git", "checkout", "--force", "-B", "b", "abc"]);

        assert_eq!(
            untrusted_checkout(argv, &["lfs".to_owned()]),
            owned(&[
                "git",
                "-c",
                "core.symlinks=false",
                "-c",
                "filter.lfs.smudge=",
                "-c",
                "filter.lfs.process=",
                "-c",
                "filter.lfs.required=false",
                "checkout",
                "--force",
                "-B",
                "b",
                "abc",
            ])
        );
    }
}
