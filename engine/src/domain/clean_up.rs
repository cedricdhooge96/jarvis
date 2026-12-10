//! The clean up after the merge (spec §5.6 "Clean up", §10 rule 7): once an Item's PR merged,
//! Jarvis removes each of its worktrees, their local branches and the stopped session, but
//! never work that is not pushed without asking. The worktrees (P1 Task 16): the Worker's, and
//! beside it ([`others_of`]) each Agent's (`gh-<n>-plan`, `-design`, `-cause`), a review item's
//! deep review's (`gh-<n>-deep`, judged against the commit it reviewed) and, after a
//! cherry-pick PR's merge, the first Worker's, as the session logs' record names them; each is
//! judged against its own head ([`head_of`]) and has its own lines and card.
//!
//! Pure: the fixed argvs the Run's job runs on the clone's host ([`status_argv`],
//! [`ahead_argv`], [`rm_argv`], [`remove_argv`], [`branch_argv`], [`PRUNE_ARGV`]), each `git`
//! one run [`hardened`] (no hook and no file monitor of the agent's, as the push), the
//! judgement of the two reads ([`judge`]: [`CleanUp::Removed`] only for a clean worktree at
//! the pushed head), the history lines ([`cleaned_up`], [`kept`], [`could_not`],
//! [`would_clean_up`], read per worktree by [`is_clean_up_line_of`]), the other worktrees'
//! work ([`other_work`]), and the Keep or Remove `choice` ([`question`], [`answer_of`]) with
//! its facts ([`facts_of`]: the worktree and its files, [`files_of`], counted by
//! [`numstat_argv`]). "Not pushed" means uncommitted changes, files git does not track,
//! ignored files the agent left (git never pushes one; the Setup's files to copy excepted,
//! Ruling R31; with the lists of the last checks run, [`IgnoredAtChecks`], not what the engine's
//! own commands wrote, Ruling R46), and commits past the PR's last pushed head. A file git does
//! not track that a build tool writes again on every run (`next-env.d.ts`, `*.tsbuildinfo`,
//! anything under `node_modules` or `.turbo`: [`is_generated`], issue #114) is not work.
//!
//! Every session row of a worktree goes (user-flow P2 Task 10): each job id its starts, resume
//! copies and relay copies got ([`session_ids`], kept by `log_purge`) is stopped first (`claude
//! stop`: an `rm` during start-up leaves the worktree behind, fact F11 c), then removed with
//! `claude rm <id>` ([`rm_argv`]), once the judge lets the worktree go (or the card's Remove).
//! What the real tool's answer says ([`rm_answer`], fact F11): an unpushed commit is discarded
//! with the value it names ([`discard_argv`]); uncommitted changes are reset and cleaned
//! ([`RESET_ARGV`], [`CLEAN_ARGV`]) and the `rm` sent again; any other refusal is sent once more
//! after a wait; a row that still stays is the line [`rm_refused`], and the git steps, which
//! decide, remove the worktree all the same. The card's Keep sends none of it. A worktree with
//! no PR (the Research or Brainstorm session's, [`no_pr_clean_ups`]) is judged against the clone's own
//! `HEAD` ([`Base::CloneHead`]). `rules` sends the work
//! ([`super::rules::Work::CleanUp`]) and writes what it came to; `answers` takes the
//! card's answer; the protocol's gate refuses a remote Remove ([`refuses_remotely`]).
//!
//! Every end of an Item sends its clean up (bounded resources, Task 3): the record's entries of
//! an ended Item whose clean up never landed and that no Keep kept are its leftovers
//! ([`leftovers`]). The record's stage folders go with the worktree's removal ([`stages_of`]: a
//! folder two records name goes with the last of them).
//!
//! Step 15 set to Ask me (P4 Task 4, Ruling R7) asks the card every time
//! ([`asks_every_time`]): the job answers [`CleanUp::nothing`] for a clean worktree, and the
//! card asks "Clean up <name>'s worktree? Keep or remove?".

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::HudState;
use super::agents::is_claude_id;
use super::flow_step::FlowStep;
use super::follow;
use super::guard::{self, WOULD};
use super::ids::{ItemId, QuestionId, Timestamp};
use super::item::{Class, Item, has_live_worker};
use super::log_purge::SessionLogs;
use super::pr_merge;
use super::question::{CleanUpFacts, CleanUpFile, FileChange, Question};
use super::rating::is_branch_name;
use super::repo_setup::copied_in;
use super::rules::Work;
use super::umbrella;
use super::worker::WorkerName;

/// What the clean up of a worktree came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CleanUp {
    /// The worktree, its branch and the session are gone.
    Removed,
    /// The worktree holds work that is not in the PR: nothing was removed.
    NotPushed {
        /// The `git status --porcelain` lines: changed and untracked files.
        files: Vec<String>,
        /// The commits past the pushed head; 0 when they could not be counted.
        commits: u32,
        /// The [`numstat_argv`] output, the changed files' line counts; none when it did not
        /// read (or before the job read it), which never fails the clean up.
        numstat: Option<String>,
        /// The worktree folder, as its host names it; `""` before the job sets it.
        worktree: String,
    },
}

impl CleanUp {
    /// A worktree that holds nothing, asked about all the same (step 15 set to Ask me, P4 Task
    /// 4): the card's facts, empty.
    #[must_use]
    pub fn nothing() -> Self {
        Self::NotPushed {
            files: Vec::new(),
            commits: 0,
            numstat: None,
            worktree: String::new(),
        }
    }

    /// A [`CleanUp::NotPushed`] with the job's own facts: its `worktree` and its `numstat`
    /// read; [`CleanUp::Removed`] as it is.
    #[must_use]
    pub fn read_in(self, worktree: &Path, numstat: Option<String>) -> Self {
        match self {
            Self::NotPushed { files, commits, .. } => Self::NotPushed {
                files,
                commits,
                numstat,
                worktree: worktree.to_string_lossy().into_owned(),
            },
            removed @ Self::Removed => removed,
        }
    }
}

/// What the commits of a worktree are judged against: the ones past it are work that is not
/// pushed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Base {
    /// A PR's last pushed head (40 hex), or `""` when it is not known: then nothing is judged
    /// pushed.
    PrHead(String),
    /// The clone's own `HEAD` ([`CLONE_HEAD_ARGV`]), read on the host: a worktree that never
    /// had a PR (the Research session's, whose prompt has it commit nothing).
    CloneHead,
}

/// The lead of every clean-up `choice`'s id.
const QUESTION_LEAD: &str = "clean-up-";

/// The card's option that keeps the worktree.
pub(crate) const KEEP: &str = "Keep";

/// The card's option that removes it all the same.
pub(crate) const REMOVE: &str = "Remove";

/// The note of an answer that is neither option.
pub(crate) const ANSWER_KEEP_OR_REMOVE: &str = "answer Keep or Remove";

/// Why a remote device's Remove is refused (§10 rule 7): it may answer Keep only.
pub const REMOVE_AT_THE_DESKTOP: &str = "removing work that is not pushed is done at the desktop";

/// The card's evidence line when the PR's head was never read; the HUD shows it in the card's box by
/// the words `fixtures/hud-lines.json` shares (`headNotKnown`).
const HEAD_NOT_KNOWN: &str = "the PR's head is not known";

/// Why a worktree folder with no `.git` is not judged: git would read the clone around it.
pub(crate) const NOT_A_WORKTREE: &str = "its worktree folder is not a git worktree";

/// Why a live Worker with no job id at the merge is not cleaned up: nothing would stop it first.
pub(crate) const STILL_STARTING: &str = "its Worker was still starting";

/// The most status lines the card shows.
const SHOWN_FILES: usize = 10;

/// The most files the card's facts carry; the rest are counted ([`CleanUpFacts::more`]).
const FACT_FILES: usize = 50;

/// The lead of [`cleaned_up`].
const CLEANED_UP: &str = "cleaned up ";
/// The lead of [`kept`].
const KEPT: &str = "kept the worktree of ";
/// The lead of [`could_not`].
const COULD_NOT: &str = "could not clean up ";
/// The lead of [`would_clean_up`].
const WOULD_CLEAN_UP: &str = "would clean up ";
/// The lead of [`retried`] (`commands`' "retried from the HUD" lead).
const RETRIED: &str = "retried from the HUD: clean up ";

/// `git worktree prune`: the clone forgets the worktrees whose folder is gone.
pub const PRUNE_ARGV: [&str; 3] = ["git", "worktree", "prune"];

/// `git status --porcelain=v1 --ignored=matching --untracked-files=all`: the worktree's
/// changed, untracked and ignored files, one per line, run in the worktree (P1 Task 16). An
/// ignored file reads `!! <path>`, and a folder an ignore pattern matches whole reads
/// `!! <folder>/` once, never each file in it; [`judge`] counts the files only (Ruling R44).
#[must_use]
pub fn status_argv() -> Vec<String> {
    owned(&[
        "git",
        "status",
        "--porcelain=v1",
        "--ignored=matching",
        "--untracked-files=all",
    ])
}

/// `git diff --numstat HEAD`: the lines added and deleted per tracked file, against the
/// worktree's last commit, run in the worktree (the card's line counts, [`files_of`]).
#[must_use]
pub fn numstat_argv() -> Vec<String> {
    owned(&["git", "diff", "--numstat", "HEAD"])
}

/// The card's files from `status` (the [`status_argv`] output, porcelain v1) and `numstat`
/// (the [`numstat_argv`] output, none when it did not read): one file per status line, `??`
/// and `!!` (an ignored file: git tracks none, so it is new to git) [`FileChange::New`], a `D`
/// in either column [`FileChange::Deleted`], an `R` [`FileChange::Renamed`] at its new path,
/// any other [`FileChange::Changed`]; `lines` the path's additions plus deletions in
/// `numstat`, none with no row or a binary one (`-`). At most [`FACT_FILES`], with the count
/// of the rest.
#[must_use]
pub fn files_of(status: &str, numstat: Option<&str>) -> (Vec<CleanUpFile>, u32) {
    let lines: Vec<&str> = status
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let more = u32::try_from(lines.len().saturating_sub(FACT_FILES)).unwrap_or(u32::MAX);
    let files = lines
        .into_iter()
        .take(FACT_FILES)
        .map(|line| {
            let code = line.get(..2).unwrap_or("");
            let change = if code == "??" || code == "!!" {
                FileChange::New
            } else if code.contains('D') {
                FileChange::Deleted
            } else if code.contains('R') {
                FileChange::Renamed
            } else {
                FileChange::Changed
            };
            let path = path_of(line);
            CleanUpFile {
                lines: numstat.and_then(|numstat| lines_of(numstat, path)),
                path: path.to_owned(),
                change,
            }
        })
        .collect();
    (files, more)
}

/// The path of a porcelain v1 status `line` (`XY <path>`), a rename's new one, without the
/// quotes git puts around one with unusual characters.
fn path_of(line: &str) -> &str {
    let (code, path) = (line.get(..2).unwrap_or(""), line.get(3..).unwrap_or(""));
    let path = if code.contains('R') {
        path.split_once(" -> ").map_or(path, |(_, new)| new)
    } else {
        path
    };
    unquoted(path)
}

/// A porcelain path without the quotes git puts around one with unusual characters.
fn unquoted(path: &str) -> &str {
    path.strip_prefix('"')
        .and_then(|path| path.strip_suffix('"'))
        .unwrap_or(path)
}

/// The added plus deleted lines of `path` in `numstat` (`<added>\t<deleted>\t<path>` rows);
/// none with no row or a binary one (`-`).
fn lines_of(numstat: &str, path: &str) -> Option<u32> {
    numstat.lines().find_map(|row| {
        let mut columns = row.splitn(3, '\t');
        let (added, deleted, of) = (columns.next()?, columns.next()?, columns.next()?);
        (unquoted(of) == path).then_some(())?;
        added
            .parse::<u32>()
            .ok()?
            .checked_add(deleted.parse::<u32>().ok()?)
    })
}

/// The card's facts for Worker `name`'s `worktree`: its `files` (status lines, [`files_of`]
/// with `numstat`) and the `commits` past the pushed head.
#[must_use]
pub fn facts_of(
    name: &WorkerName,
    worktree: &str,
    files: &[String],
    numstat: Option<&str>,
    commits: u32,
) -> CleanUpFacts {
    let (files, more) = files_of(&files.join("\n"), numstat);
    CleanUpFacts {
        worker: name.to_string(),
        worktree: worktree.to_owned(),
        files,
        more,
        commits,
    }
}

/// `git rev-list --count <head>..HEAD`: the commits past the PR's pushed `head`, run in the
/// worktree; none unless `head` is a full 40-character hex oid (it goes on a command line).
#[must_use]
pub fn ahead_argv(head: &str) -> Option<Vec<String>> {
    is_full_oid(head).then(|| {
        owned(&["git", "rev-list", "--count"])
            .into_iter()
            .chain([format!("{head}..HEAD")])
            .collect()
    })
}

/// `git --version`, run in the worktree folder: it runs only while the folder is there (the
/// helper refuses a `cwd` that is not), and reads nothing of any repository.
pub const EXISTS_ARGV: [&str; 2] = ["git", "--version"];

/// The branch of the worktree of `name`, Item `item`'s: the Item's own branch when `name` is
/// its Worker's and the Setup's pattern named it (`Item.branch`, issue #89), else
/// `worktree-<name>`, the branch `claude --worktree <name>` makes (a planner's, a cherry-pick's,
/// an Item with no pattern).
#[must_use]
pub fn branch_of(item: Option<&Item>, name: &WorkerName) -> String {
    item.filter(|item| WorkerName::of_item_as(item, None).as_ref() == Some(name))
        .filter(|item| item.cherry_pick_of.is_none())
        .and_then(|item| item.branch.clone())
        .unwrap_or_else(|| format!("worktree-{name}"))
}

/// `git rev-parse --verify --quiet refs/heads/<branch>`, run in the clone: exit 0 while the
/// worktree's branch ([`branch_of`]) is there, exit 1 once it is gone.
#[must_use]
pub fn has_branch_argv(branch: &str) -> Vec<String> {
    owned(&["git", "rev-parse", "--verify", "--quiet"])
        .into_iter()
        .chain([format!("refs/heads/{branch}")])
        .collect()
}

/// `git rev-list --count <head>..<branch>`, run in the clone: the worktree branch's commits past
/// the pushed `head` once its worktree folder is gone; none unless `head` is 40 hex.
#[must_use]
pub fn branch_ahead_argv(head: &str, branch: &str) -> Option<Vec<String>> {
    let mut argv = ahead_argv(head)?;
    let range = argv.pop()?;
    let head = range.strip_suffix("..HEAD")?;
    argv.push(format!("{head}..{branch}"));
    Some(argv)
}

/// `claude rm <id>`: the stopped session's job row, and its worktree and branch when the
/// worktree is clean; none for an id that may not go on a command line.
#[must_use]
pub fn rm_argv(id: &str) -> Option<Vec<String>> {
    is_claude_id(id).then(|| owned(&["claude", "rm", id]))
}

/// `claude rm <id> --discard-unpushed <value>`: the row whose `rm` refused an unpushed commit
/// (fact F11 a), its worktree and commits discarded; `value` is [`RmAnswer::Unpushed`]'s.
#[must_use]
pub fn discard_argv(id: &str, value: &str) -> Option<Vec<String>> {
    (is_claude_id(id) && is_discard_value(value))
        .then(|| owned(&["claude", "rm", id, "--discard-unpushed", value]))
}

/// `git reset --hard`, run in the worktree: its uncommitted changes go before an `rm` again
/// (fact F11 b). Only once the clean up removes the worktree.
pub const RESET_ARGV: [&str; 3] = ["git", "reset", "--hard"];

/// `git clean -fdx`, run in the worktree after [`RESET_ARGV`]: its untracked and ignored files go.
pub const CLEAN_ARGV: [&str; 3] = ["git", "clean", "-fdx"];

/// `argv`, one `git` call of the clean up, with no hook and no file monitor of the clone's or the
/// worktree's (final review I5): `-c core.hooksPath=<hooks> -c core.fsmonitor=false` after
/// `git`, as the push has them (`publish::push_argv`, Rulings R34 and R38). `hooks` is the
/// host's unmade `publish::NO_HOOKS` folder. The clean up runs with the user's rights outside
/// the session lock, and the agent may write `.git/hooks` and `core.fsmonitor`: `git reset
/// --hard` writes the index (`post-index-change`, the monitor), `git branch -D` runs
/// `reference-transaction`. Any other `argv` is as it is.
#[must_use]
pub fn hardened(argv: Vec<String>, hooks: &Path) -> Vec<String> {
    let Some((program, words)) = argv.split_first().filter(|(program, _)| *program == "git") else {
        return argv;
    };
    let mut out = vec![
        program.clone(),
        "-c".to_owned(),
        format!("core.hooksPath={}", hooks.display()),
        "-c".to_owned(),
        "core.fsmonitor=false".to_owned(),
    ];
    out.extend_from_slice(words);
    out
}

/// `git rev-parse --verify HEAD`, run in the clone: the commit [`Base::CloneHead`] judges against.
pub const CLONE_HEAD_ARGV: [&str; 4] = ["git", "rev-parse", "--verify", "HEAD"];

/// The words of an `rm` refusal that names the value to discard with (fact F11 a).
const DISCARD_FLAG: &str = "--discard-unpushed ";

/// The words of an `rm` refusal of uncommitted changes (fact F11 b).
const UNCOMMITTED: &str = "uncommitted changes";

/// The words of an `rm` of a row that is not there (any more): nothing is left to remove.
const NO_JOB: &str = "No job matching";

/// The lead of [`rm_refused`].
const RM_REFUSED: &str = " refused: ";

/// What one `claude rm <id>` answered (fact F11), from its exit code and its stdout and
/// stderr together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RmAnswer {
    /// Exit 0: the row is gone, and the worktree with it when it was clean.
    Removed,
    /// No such row (any more): nothing to remove.
    Gone,
    /// It keeps a commit that is on no remote; `discard` is the value
    /// `--discard-unpushed` takes (`<40 hex>@<32 hex>`).
    Unpushed {
        /// The value to discard with.
        discard: String,
    },
    /// It keeps uncommitted changes (no value: a reset and a clean clear it).
    Uncommitted,
    /// Any other refusal (a relay copy's shared worktree, "may be restarting"): its first line.
    Other(String),
}

/// What `claude rm <id>` answered: `code` its exit code, `text` its stdout and stderr. The
/// refusal quotes the agent's commit message, so text the agent wrote never decides: a row not
/// there is "No job matching" on the first line only, and an unpushed refusal's value is taken
/// only from the last `claude rm <id> --discard-unpushed <value>` of this same `id` (the tool's
/// suggestion ends the refusal), only in F11's shape, since it goes on a command line; a
/// refusal that names no value reads as [`RmAnswer::Other`].
#[must_use]
pub fn rm_answer(id: &str, code: Option<i32>, text: &str) -> RmAnswer {
    if code == Some(0) {
        return RmAnswer::Removed;
    }
    // The refusal quotes the agent's commit message (F11 a): only the tool's own words count,
    // its first line for a row that is not there and its last suggestion for the value.
    if first_line(text).contains(NO_JOB) {
        return RmAnswer::Gone;
    }
    let ask = format!("claude rm {id} {DISCARD_FLAG}");
    if let Some((_, rest)) = text.rsplit_once(ask.as_str()) {
        let value = rest.split_whitespace().next().unwrap_or_default();
        if is_discard_value(value) {
            return RmAnswer::Unpushed {
                discard: value.to_owned(),
            };
        }
    } else if text.contains(UNCOMMITTED) {
        return RmAnswer::Uncommitted;
    }
    RmAnswer::Other(first_line(text))
}

/// The first line of `text` with words: what [`rm_refused`] quotes of a refusal.
#[must_use]
pub fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("claude rm exited with no words")
        .to_owned()
}

/// Whether `value` is F11's discard value: 40 hex (the commit), `@`, 32 hex (the worktree).
fn is_discard_value(value: &str) -> bool {
    let hex =
        |part: &str, len: usize| part.len() == len && part.bytes().all(|b| b.is_ascii_hexdigit());
    value
        .split_once('@')
        .is_some_and(|(commit, worktree)| hex(commit, 40) && hex(worktree, 32))
}

/// The line of a session row that stayed: "claude rm <id> refused: <first line>" (its last
/// answer's first line); the worktree goes with git all the same.
#[must_use]
pub fn rm_refused(id: &str, first_line: &str) -> String {
    format!("claude rm {id}{RM_REFUSED}{first_line}")
}

/// The line of a stage folder the clean up's unstage left (bounded resources, final review
/// I7): "stage folder <folder> stayed: <why>"; the worktree is gone all the same.
#[must_use]
pub fn stage_stayed(folder: &str, why: &str) -> String {
    format!("stage folder {folder} stayed: {why}")
}

/// The reason of the [`could_not`] line of a clean up that removed the worktree but left
/// `count` things it made (session rows, stage folders; final review I7, Ruling R24): "the
/// worktree is removed, but <count> thing(s) it made stayed". The record stays open, so the
/// sweep lists them and the purge keeps it; a `retry` runs the clean up again.
#[must_use]
pub fn left_over(count: usize) -> String {
    let things = if count == 1 { "thing" } else { "things" };
    format!("the worktree is removed, but {count} {things} it made stayed")
}

/// The job ids whose rows the clean up of Item `item`'s worktree `name` stops and removes:
/// each its record in the session logs holds (`log_purge`: every start, resume copy and relay
/// copy), then `live` (the Item's Worker's own id, which a record from before Task 10 lacks),
/// each once, only ids that may go on a command line.
#[must_use]
pub fn session_ids(
    state: &HudState,
    item: &ItemId,
    name: &WorkerName,
    live: Option<&str>,
) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    let recorded = state
        .session_logs
        .iter()
        .filter(|record| record.item == *item && record.name == name.as_str())
        .flat_map(|record| record.ids.iter().map(String::as_str));
    for id in recorded.chain(live) {
        if is_claude_id(id) && !ids.iter().any(|known| known == id) {
            ids.push(id.to_owned());
        }
    }
    ids
}

/// `git worktree remove --force --force <worktree>`, run in the clone: the double force
/// passes the lock a stopped session leaves (fact F8) and drops what the worktree holds.
#[must_use]
pub fn remove_argv(worktree: &Path) -> Vec<String> {
    owned(&["git", "worktree", "remove", "--force", "--force"])
        .into_iter()
        .chain([worktree.to_string_lossy().into_owned()])
        .collect()
}

/// `git branch -D worktree-<name>`, run in the clone: the branch `claude --worktree <name>`
/// made (fact F4).
#[must_use]
pub fn branch_argv(name: &WorkerName) -> Vec<String> {
    owned(&["git", "branch", "-D"])
        .into_iter()
        .chain([format!("worktree-{name}")])
        .collect()
}

/// `git rev-parse --abbrev-ref HEAD`, run in the worktree: the branch the Worker works on
/// (the prompt has it make its own), or `HEAD` when it is detached.
pub const CURRENT_BRANCH_ARGV: [&str; 4] = ["git", "rev-parse", "--abbrev-ref", "HEAD"];

/// `git symbolic-ref --quiet --short refs/remotes/origin/HEAD`, run in the clone: the clone's
/// default branch as `origin/<name>` ([`default_branch_of`]).
pub const DEFAULT_BRANCH_ARGV: [&str; 5] = [
    "git",
    "symbolic-ref",
    "--quiet",
    "--short",
    "refs/remotes/origin/HEAD",
];

/// The default branch a [`DEFAULT_BRANCH_ARGV`] output names: `origin/<name>` read as
/// `<name>`; none for any other output.
#[must_use]
pub fn default_branch_of(read: &str) -> Option<String> {
    read.trim()
        .strip_prefix("origin/")
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}

/// The Worker's own branch the clean up deletes beside `worktree-<name>` (final review 4,
/// Ruling F4), from `read` (the [`CURRENT_BRANCH_ARGV`] output): only a branch name
/// (`rating::is_branch_name`: not `HEAD`, the detached worktree's answer), not `worktree-<name>`
/// ([`branch_argv`] deletes that one), and not the clone's `default` branch. Without a
/// `default` read, none: a branch Jarvis cannot tell from the default one stays.
#[must_use]
pub fn own_branch(read: &str, name: &WorkerName, default: Option<&str>) -> Option<String> {
    let default = default?;
    let branch = read.trim();
    (is_branch_name(branch) && branch != format!("worktree-{name}") && branch != default)
        .then(|| branch.to_owned())
}

/// `git branch -D <branch>`, run in the clone: the Worker's own branch ([`own_branch`], a
/// branch name, so never read as a flag); a "not found" answer counts as done.
#[must_use]
pub fn own_branch_argv(branch: &str) -> Vec<String> {
    owned(&["git", "branch", "-D"])
        .into_iter()
        .chain([branch.to_owned()])
        .collect()
}

/// The `git branch -D` calls of a clean up of the worktree of `name`, each branch once:
/// `claude --worktree`'s own `worktree-<name>` ([`branch_argv`]), the worktree's `branch` when
/// the Setup's pattern named it (issue #89, [`branch_of`]), and the branch the Worker made
/// (`own`, [`own_branch`]).
#[must_use]
pub fn delete_argvs(name: &WorkerName, branch: &str, own: Option<&str>) -> Vec<Vec<String>> {
    let made = format!("worktree-{name}");
    let mut names: Vec<&str> = Vec::new();
    for other in std::iter::once(branch).chain(own) {
        if other != made && !names.contains(&other) {
            names.push(other);
        }
    }
    std::iter::once(branch_argv(name))
        .chain(names.into_iter().map(own_branch_argv))
        .collect()
}

/// `git fetch --quiet --no-tags origin <head>`: the PR's pushed head, when the clone does not
/// hold it (GitHub's "Update branch" made it), so the commits past it read; none unless `head`
/// is a full 40-character hex oid (it goes on a command line).
#[must_use]
pub fn fetch_argv(head: &str) -> Option<Vec<String>> {
    is_full_oid(head).then(|| {
        owned(&["git", "fetch", "--quiet", "--no-tags", "origin"])
            .into_iter()
            .chain([head.to_owned()])
            .collect()
    })
}

/// Whether `head` is a full 40-character hex oid.
fn is_full_oid(head: &str) -> bool {
    head.len() == 40 && head.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether `stderr` of [`branch_argv`] says the branch is not there: it counts as removed.
#[must_use]
pub fn branch_was_gone(stderr: &str) -> bool {
    stderr.contains("not found")
}

/// What the two reads say: [`CleanUp::Removed`] only when `status` (the [`status_argv`]
/// output) holds no line but the Setup's files to copy (`copied`, [`copied_in`]: put in on
/// purpose, Ruling R31), ignored folders and ignored files that are not the agent's, and
/// `ahead` (the [`ahead_argv`] count) read 0; an unread `ahead` is [`CleanUp::NotPushed`] with
/// `commits: 0`, so an unknown head never removes anything. An ignored file the agent left
/// counts (spec §5.6: "ignored files the agent changed"): git never pushes one. With `agents`
/// (the worktree's [`IgnoredAtChecks::agents_of`]: what was there when the engine last ran the
/// checks, Ruling R46) only those count, so a file the checks, the install or the QA's dev
/// server wrote asks nothing; with none (no checks ran in that worktree, or its list was cut
/// short) every ignored file counts. An ignored folder (`!! <folder>/`) never does (Ruling
/// R44): it is install output or a build cache, which the engine's own install makes (D6); an
/// ignored file the agent put inside one is missed. An untracked or ignored file a build tool
/// writes again on every run ([`is_generated`], issue #114) never counts either; tracked, its
/// change does.
#[must_use]
pub fn judge(
    status: &str,
    ahead: Option<u32>,
    (copied, agents): (&[String], Option<&[String]>),
) -> CleanUp {
    let files: Vec<String> = status
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter(|line| !(line.starts_with("!! ") && path_of(line).ends_with('/')))
        .filter(|line| {
            !line.starts_with("!! ")
                || agents.is_none_or(|agents| agents.iter().any(|path| path == path_of(line)))
        })
        .filter(|line| !copied_in(path_of(line), copied))
        .filter(|line| !(is_new_to_git(line) && is_generated(path_of(line))))
        .map(str::to_owned)
        .collect();
    if files.is_empty() && ahead == Some(0) {
        return CleanUp::Removed;
    }
    CleanUp::NotPushed {
        files,
        commits: ahead.unwrap_or(0),
        numstat: None,
        worktree: String::new(),
    }
}

/// The file names a build tool writes again on every run (issue #114): Next.js's type file.
const GENERATED_NAMES: [&str; 1] = ["next-env.d.ts"];

/// The file name endings a build tool writes again on every run (issue #114): TypeScript's
/// incremental build state.
const GENERATED_ENDINGS: [&str; 1] = [".tsbuildinfo"];

/// The folders whose every file a tool writes (issue #114): the install's packages and
/// Turborepo's cache and logs.
const GENERATED_FOLDERS: [&str; 2] = ["node_modules", ".turbo"];

/// Whether a status `line` is a file git does not track: untracked (`??`) or ignored (`!!`).
/// A tracked file's change is never judged generated.
fn is_new_to_git(line: &str) -> bool {
    line.starts_with("?? ") || line.starts_with("!! ")
}

/// Whether `path` (a status path, `/` between folders) is a file a build tool writes again on
/// every run, so it holds nothing a person wrote (issue #114): its name is one of
/// [`GENERATED_NAMES`] or ends with one of [`GENERATED_ENDINGS`] (and is more than the
/// ending), or a folder on its way is one of [`GENERATED_FOLDERS`]. [`judge`] counts it only
/// when git tracks it.
#[must_use]
pub fn is_generated(path: &str) -> bool {
    let mut parts = path.trim_end_matches('/').rsplit('/');
    let name = parts.next().unwrap_or_default();
    GENERATED_NAMES.contains(&name)
        || GENERATED_ENDINGS
            .iter()
            .any(|ending| name.len() > ending.len() && name.ends_with(ending))
        || parts.any(|folder| GENERATED_FOLDERS.contains(&folder))
}

/// The most paths each list of [`IgnoredAtChecks`] keeps.
pub const IGNORED_PATHS: usize = 200;

/// The ignored files (never a folder: `!! <folder>/`, Ruling R44) of `status`, a
/// [`status_argv`] read, each path as [`judge`] reads it.
#[must_use]
pub fn ignored_files(status: &str) -> Vec<String> {
    status
        .lines()
        .filter(|line| line.starts_with("!! "))
        .map(path_of)
        .filter(|path| !path.is_empty() && !path.ends_with('/'))
        .map(str::to_owned)
        .collect()
}

/// What one run of the Checks step read of its worktree's ignored files ([`ignored_files`]
/// of a [`status_argv`] read, Ruling R46): `before` its first command (the agent's state at its
/// end), and `after` its last, none when no command ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IgnoredRead {
    /// Before the install.
    pub before: Vec<String>,
    /// After the last command; none when none ran.
    pub after: Option<Vec<String>>,
}

/// Engine-only on the Item (Ruling R46, review I2): the ignored files of its Worker's worktree
/// as the engine's last checks run found them, so the clean up counts the agent's and not the
/// ones the engine's own commands wrote (an install's, a lint's `.eslintcache`, a test's
/// `coverage.xml`). Kept per worktree: another worktree's ignored files all count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IgnoredAtChecks {
    /// The Worker's name: the worktree the lists are of.
    pub worktree: String,
    /// The ignored files there before the last run's first command, less the engine's; at
    /// most [`IGNORED_PATHS`].
    pub agents: Vec<String>,
    /// The ignored files the engine's runs wrote there (after a run's last command, not before
    /// its first), over every run; at most [`IGNORED_PATHS`]: one cut off counts as the
    /// agent's at the next run, which asks, never removes.
    pub engines: Vec<String>,
    /// The agent's files are not known: they were more than [`IGNORED_PATHS`], or the last
    /// run did not read them. Every ignored file counts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsure: bool,
}

impl IgnoredAtChecks {
    /// The lists after a checks run in `worktree` that read `read`, `last` the Item's lists
    /// before it: the engine's files are `last`'s (of the same worktree) and what this run's
    /// commands wrote; the agent's are what was there before the run, less the engine's. A run
    /// that did not read them (`read` none) keeps the engine's and leaves the agent's
    /// [`unsure`](Self::unsure).
    #[must_use]
    pub fn after(last: Option<&Self>, worktree: &WorkerName, read: Option<&IgnoredRead>) -> Self {
        let mut engines: Vec<String> = last
            .filter(|last| last.worktree == worktree.as_str())
            .map(|last| last.engines.clone())
            .unwrap_or_default();
        let Some(read) = read else {
            return Self {
                worktree: worktree.as_str().to_owned(),
                agents: Vec::new(),
                engines,
                unsure: true,
            };
        };
        let agents: Vec<String> = read
            .before
            .iter()
            .filter(|path| !engines.contains(path))
            .cloned()
            .collect();
        for path in read.after.iter().flatten() {
            if !read.before.contains(path) && !engines.contains(path) {
                engines.push(path.clone());
            }
        }
        engines.truncate(IGNORED_PATHS);
        let unsure = agents.len() > IGNORED_PATHS;
        Self {
            worktree: worktree.as_str().to_owned(),
            agents: if unsure { Vec::new() } else { agents },
            engines,
            unsure,
        }
    }

    /// The agent's ignored files in `worktree` for [`judge`]; none (every ignored file counts)
    /// with no lists, another worktree's, or [`unsure`](Self::unsure) ones.
    #[must_use]
    pub fn agents_of<'a>(this: Option<&'a Self>, worktree: &WorkerName) -> Option<&'a [String]> {
        this.filter(|this| this.worktree == worktree.as_str() && !this.unsure)
            .map(|this| this.agents.as_slice())
    }
}

/// The line of a clean up that removed it all: "cleaned up <name>".
#[must_use]
pub fn cleaned_up(name: &WorkerName) -> String {
    format!("{CLEANED_UP}{name}")
}

/// The line of the card's Keep: "kept the worktree of <name>".
#[must_use]
pub fn kept(name: &WorkerName) -> String {
    format!("{KEPT}{name}")
}

/// The line of a clean up that did not run: "could not clean up <name>: <reason>".
#[must_use]
pub fn could_not(name: &WorkerName, reason: &str) -> String {
    format!("{COULD_NOT}{name}: {reason}")
}

/// The line of a clean up the write guard held: "would clean up <name>".
#[must_use]
pub fn would_clean_up(name: &WorkerName) -> String {
    debug_assert!(WOULD_CLEAN_UP.starts_with(WOULD));
    format!("{WOULD_CLEAN_UP}{name}")
}

/// Whether `line` is a [`would_clean_up`] line: the write guard held the clean up.
#[must_use]
pub(crate) fn is_would_clean_up(line: &str) -> bool {
    line.starts_with(WOULD_CLEAN_UP)
}

/// Whether `line` is one of the clean up's lines: it ended, or the guard held it.
#[must_use]
pub fn is_clean_up_line(line: &str) -> bool {
    [CLEANED_UP, KEPT, COULD_NOT, WOULD_CLEAN_UP]
        .iter()
        .any(|lead| line.starts_with(lead))
}

/// Whether `line` is one of the clean up's lines of worktree `name` (never another's whose
/// name `name` starts: `gh-15` is not `gh-15-plan`).
#[must_use]
pub fn is_clean_up_line_of(line: &str, name: &WorkerName) -> bool {
    line == cleaned_up(name)
        || line == kept(name)
        || line == would_clean_up(name)
        || failed_of(line, name)
}

/// The worktree a [`kept`] or [`could_not`] line names: a worktree the clean up left behind
/// when it is its newest clean-up line (`batch_report`'s "Left behind").
#[must_use]
pub(crate) fn left_in(line: &str) -> Option<WorkerName> {
    if let Some(name) = line.strip_prefix(KEPT) {
        return WorkerName::new(name);
    }
    let (name, _) = line.strip_prefix(COULD_NOT)?.split_once(": ")?;
    WorkerName::new(name)
}

/// Whether `line` is the [`could_not`] line of worktree `name`.
#[must_use]
pub fn failed_of(line: &str, name: &WorkerName) -> bool {
    line.strip_prefix(COULD_NOT)
        .and_then(|rest| rest.strip_prefix(name.as_str()))
        .is_some_and(|rest| rest.starts_with(": "))
}

/// The worktree names beside its own Worker's that the clean up after Item `id`'s merge
/// removes (P1 Task 16, spec §5.6): each Agent's (`gh-<n>-plan`, `-design`, `-cause`) and,
/// on a cherry-pick, the Item's first Worker's (`gh-<n>`), as the session logs' record names
/// them (`log_purge`: every Worker and Agent whose start Jarvis handed out for the Item), less
/// those whose clean up landed (the record's clock runs) and the Item's live Worker or Agent.
/// The Item's own name is left out (its own Worker's clean up is `rules::clean_up_work`) but
/// when the Item has no own Worker and its last start was refused as not trusted
/// (`rules::refused_untrusted`: `claude` ran no session): then its own record is cleaned up
/// here too (bounded resources, Rulings R6 and R7). A failed or taken-back start's `--bg` may
/// have run, so its own worktree waits for the sweep, which reads the real rows.
#[must_use]
pub(crate) fn others_of(state: &HudState, id: &ItemId, item: &Item) -> Vec<WorkerName> {
    let no_own_worker = item
        .worker
        .as_ref()
        .is_none_or(|worker| worker.role.is_some());
    let own = WorkerName::of_item_as(item, None)
        .filter(|_| !(no_own_worker && super::rules::refused_untrusted(item)));
    let live = item
        .worker
        .as_ref()
        .filter(|worker| worker.state.is_live())
        .and_then(|worker| WorkerName::of_item_as(item, worker.role));
    // The Item's Worker or Agent whose last start or resume may have run unseen (Ruling R9,
    // `Worker::start_unconfirmed`): its worktree is the sweep's.
    let unconfirmed = item
        .worker
        .as_ref()
        .filter(|worker| worker.start_unconfirmed)
        .and_then(|worker| WorkerName::of_item_as(item, worker.role));
    // A running deep review may not have made its worktree yet: its outcome cleans it up
    // (`deep_review::landed`), so no clean up runs before the worktree exists.
    let deep = super::deep_review::running_worktree(item);
    state
        .session_logs
        .iter()
        .filter(|record| record.item == *id && record.cleaned_at.is_none())
        .filter_map(|record| WorkerName::new(record.name.as_str()))
        .filter(|name| {
            Some(name) != own.as_ref()
                && Some(name) != live.as_ref()
                && Some(name) != unconfirmed.as_ref()
                && Some(name) != deep.as_ref()
        })
        .collect()
}

/// The head the worktree `name` of `item` is judged against: the merged PR's last pushed head,
/// and on a cherry-pick, for any worktree but the cherry-pick Worker's own, the head of the PR
/// whose merge started it (`item.mergedHead`: the first Worker and the Agents worked for that
/// PR); for a deep review's worktree the commit it reviewed; `""` when it is not known (then
/// nothing is judged pushed).
#[must_use]
pub(crate) fn head_of(item: &Item, name: &WorkerName) -> String {
    // A deep review's worktree holds the commit it reviewed, never the PR's newer head: judged
    // against that, a push after it would read as work that is not pushed and ask Keep or Remove
    // of a worktree Jarvis never wrote in.
    if let Some(deep) = item
        .requested_review
        .as_ref()
        .and_then(|review| review.deep.as_ref())
        .filter(|deep| deep.worktree == name.as_str())
    {
        return deep.head.clone();
    }
    let own = WorkerName::of_item_as(item, None);
    let head = if item.cherry_pick_of.is_some() && Some(name) != own.as_ref() {
        item.merged_head.clone()
    } else {
        item.pr.as_ref().and_then(|pr| pr.head.clone())
    };
    head.unwrap_or_default()
}

/// The clean up of worktree `name` beside Item `id`'s own Worker's ([`others_of`]), `force`
/// the card's Remove: no live job id (its rows are the record's, [`session_ids`]), sent at
/// once (nothing of it runs). Judged against [`head_of`], or the clone's `HEAD` for an Item
/// that never had a PR (a Research or Brainstorm Item's, [`no_pr_clean_ups`]; its `retry` too).
/// A deep review's worktree is always forced: a deep review never writes, so there is nothing
/// to judge, and the judge's `git status` in a fork's tree would run the user's clean filter on
/// the fork's files and read each symlink checked out as a plain file as a change (a KEEP card
/// for nothing).
#[must_use]
pub(crate) fn other_work(id: &ItemId, item: &Item, name: WorkerName, force: bool) -> Work {
    let force = force || super::deep_review::worktree(item).as_ref() == Some(&name);
    let base = if item.pr.is_none() && item.cherry_pick_of.is_none() {
        Base::CloneHead
    } else {
        Base::PrHead(head_of(item, &name))
    };
    Work::CleanUp {
        item: id.clone(),
        base,
        name,
        id: None,
        force,
    }
}

/// The clean ups once the user ended Research Item `id` with Done (P4 Task 7, D7), or approved a
/// Brainstorm Item's design (Task 8): each of its Agents' worktrees the session logs' record
/// names ([`others_of`]: the Research or Brainstorm session's),
/// judged against the clone's `HEAD` (no PR was ever made: no KEEP card unless the worktree
/// holds a commit), so each record gets its clock. Under the write guard (`guarded`) none, and
/// the line [`would_clean_up`] for each, once since `began_at`.
pub(crate) fn no_pr_clean_ups(
    state: &mut HudState,
    id: &ItemId,
    guarded: bool,
    began_at: Option<u64>,
    now: &Timestamp,
) -> Vec<Work> {
    let Some(item) = state.items.get(id) else {
        return Vec::new();
    };
    let names = others_of(state, id, item);
    if guarded {
        if let Some(item) = state.items.get_mut(id) {
            for name in &names {
                item.add_once(now, would_clean_up(name), began_at);
            }
        }
        return Vec::new();
    }
    names
        .into_iter()
        .map(|name| other_work(id, item, name, false))
        .collect()
}

/// Whether worktree `name`'s clean up ended on `item` since `began_at`: one of its lines, a
/// "would" line only while the guard is on (`guarded`).
#[must_use]
pub(crate) fn ended_of(
    item: &Item,
    name: &WorkerName,
    began_at: Option<u64>,
    guarded: bool,
) -> bool {
    item.lines_since(began_at)
        .any(|line| is_clean_up_line_of(line, name) && guard::holds(line, guarded))
}

/// The line of a `retry` that sends worktree `name`'s failed clean up again: "retried from the
/// HUD: clean up <name> again" (the lead every `retry` line has).
#[must_use]
pub fn retried(name: &WorkerName) -> String {
    format!("{RETRIED}{name} again")
}

/// The key (epoch ms) of the newest line that sent worktree `name`'s clean up of `item`: a
/// merge line (`merged`, the cherry-pick PR's, a merge only shown or one GitHub ended before
/// the Yes), a skip's (P3 Task 6), each end line of bounded resources Task 3 (a PR closed or
/// not read while its issue reads done, a PR that stays open, a cherry-pick PR left to you, a
/// closed umbrella, an Item gone from the board, "left blocked by you") or a [`retried`] line
/// of `name`; none before any. Its end is counted from there ([`ended_of`]), in any Run, and a
/// resumed batch sends again a clean up sent since its start (`rules::clean_ups_again`).
#[must_use]
pub(crate) fn sent_at(item: &Item, name: &WorkerName) -> Option<u64> {
    let retry = retried(name);
    item.history
        .iter()
        .rev()
        .find(|(_, line)| {
            [
                follow::MERGED,
                follow::MERGED_SHOWN,
                follow::MERGED_ON_GITHUB,
                follow::PR_CLOSED_ISSUE_DONE,
                follow::PR_UNREAD_ISSUE_DONE,
                pr_merge::CHERRY_PICK_MERGED,
                super::commands::OWNER_SKIP,
                super::batch_report::LEFT_BLOCKED_LINE,
            ]
            .contains(&line.as_str())
                || follow::is_pr_stays_open(line)
                || pr_merge::is_left_to_you(line)
                || umbrella::is_closed_umbrella(line)
                || line.starts_with(super::probe::GONE_FROM_THE_BOARD)
                || **line == retry
        })
        .map(|(key, _)| *key)
}

/// Whether worktree `name`'s clean up failed last on `item`: its newest clean-up line that
/// landed (never a guarded "would" line) is its [`could_not`] line, with no [`retried`] line
/// after it (a `retry` in flight). A `retry` sends it again.
#[must_use]
pub(crate) fn failed_last(item: &Item, name: &WorkerName) -> bool {
    let retry = retried(name);
    item.lines_since(None)
        .rev()
        .find(|line| {
            (is_clean_up_line_of(line, name) && guard::holds(line, false)) || *line == retry
        })
        .is_some_and(|line| failed_of(line, name))
}

/// The worktree a clean-up card (`question`) asks about: its facts' Worker or Agent.
#[must_use]
pub(crate) fn card_name(question: &Question) -> Option<WorkerName> {
    match question {
        Question::Choice {
            clean_up: Some(facts),
            ..
        } => WorkerName::new(facts.worker.as_str()),
        _ => None,
    }
}

/// The id the card is first asked under: `clean-up-<item id>` (a re-ask numbers it).
#[must_use]
pub fn prefix(item: &ItemId) -> String {
    format!("{QUESTION_LEAD}{}", item.as_str())
}

/// Whether `question` (id `id`) is a clean-up `choice`.
#[must_use]
pub fn is_clean_up(id: &QuestionId, question: &Question) -> bool {
    matches!(question, Question::Choice { .. }) && id.as_str().starts_with(QUESTION_LEAD)
}

/// The Keep or Remove `choice` of Item `item`'s Worker `name`, whose worktree holds `files`
/// (status lines) and `facts.commits` past the PR's pushed `head`: Keep recommended; the
/// evidence the first ten status lines, then "<n> commits not in <head12>" when there are any,
/// or "the PR's head is not known" when `head` is `""`. It carries `facts` ([`facts_of`]).
#[must_use]
pub fn question(
    item: &ItemId,
    name: &WorkerName,
    head: &str,
    files: &[String],
    facts: CleanUpFacts,
    now: &Timestamp,
) -> Question {
    let commits = facts.commits;
    let mut evidence: Vec<String> = files.iter().take(SHOWN_FILES).cloned().collect();
    if head.is_empty() {
        evidence.push(HEAD_NOT_KNOWN.to_owned());
    } else if commits > 0 {
        let head12: String = head.chars().take(12).collect();
        evidence.push(format!("{commits} commits not in {head12}"));
    }
    // Step 15 set to Ask me asks the card for a worktree that holds nothing too (P4 Task 4).
    let question = if files.is_empty() && commits == 0 && !head.is_empty() {
        format!("Clean up {name}'s worktree? Keep or remove?")
    } else {
        format!("{name}'s worktree holds changes that are not in the PR. Keep or remove?")
    };
    Question::Choice {
        item: Some(item.clone()),
        repo: None,
        question,
        recommended: Some(KEEP.to_owned()),
        why: None,
        evidence: evidence.join("\n"),
        options: vec![KEEP.to_owned(), REMOVE.to_owned()],
        notes: None,
        draft: None,
        merge: None,
        clean_up: Some(facts),
        setup: None,
        round: None,
        dispute: None,
        link: None,
        lane: None,
        asked_at: now.clone(),
    }
}

/// Whether the clean up of Item `id` asks its Keep or Remove card every time (P4 Task 4, Ruling
/// R7): step 15 set to Ask me (its verdict `AsksYou`), so the job asks for a worktree that holds
/// nothing as well.
#[must_use]
pub(crate) fn asks_every_time(
    state: &HudState,
    inbox: &std::collections::BTreeMap<super::ids::InboxId, super::inbox::InboxDoc>,
    id: &ItemId,
) -> bool {
    state.items.get(id).is_some_and(|item| {
        matches!(
            super::flow::step_verdict(
                state,
                inbox,
                (Some(id), item),
                super::flow_step::BuiltInStep::CleanUp,
                None
            ),
            super::flow::Judged::AsksYou(_)
        )
    })
}

/// What an answer to the card asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanUpAnswer {
    /// Keep the worktree.
    Keep,
    /// Remove it all the same.
    Remove,
    /// Neither: asked again.
    Other,
}

/// What `answer` (trimmed, in any case) to the card asks.
#[must_use]
pub fn answer_of(answer: &str) -> CleanUpAnswer {
    let answer = answer.trim();
    if answer.eq_ignore_ascii_case(KEEP) {
        CleanUpAnswer::Keep
    } else if answer.eq_ignore_ascii_case(REMOVE) {
        CleanUpAnswer::Remove
    } else {
        CleanUpAnswer::Other
    }
}

/// Whether an answer `answer` to Question `question` is one a remote device may not send
/// (§10 rule 7): a Remove of a clean-up card.
#[must_use]
pub fn refuses_remotely(question: &QuestionId, answer: &str) -> bool {
    question.as_str().starts_with(QUESTION_LEAD) && answer_of(answer) == CleanUpAnswer::Remove
}

fn owned(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// The leftovers the record names (bounded resources, Task 3): each worktree of an Item that
/// ended (Done, Skipped, left blocked, or gone from the state) whose clean up never landed and
/// that the card's Keep did not keep (`cleaned_at` and `kept_at` none). Every end of an Item
/// sends its clean up, so after each clean up landed this is empty; a record whose Item left with
/// no clean up (an undone seed, a carry, a store from before schema 12) stays on it until the
/// sweep closes it by its record.
#[must_use]
pub(crate) fn leftovers(state: &HudState) -> Vec<(ItemId, WorkerName)> {
    state
        .session_logs
        .iter()
        .filter(|record| record.cleaned_at.is_none() && record.kept_at.is_none())
        .filter(|record| state.items.get(&record.item).is_none_or(ended))
        .filter_map(|record| Some((record.item.clone(), WorkerName::new(record.name.as_str())?)))
        .collect()
}

/// Trims the history of each Item that ended and whose clean up is over to its newest
/// [`ENDED_HISTORY_LINES`](super::item::ENDED_HISTORY_LINES) lines (bounded resources, Task 4;
/// the Board commit calls it). An Item is trimmed when it [`ended`], has no live Worker, is no
/// longer in [`FlowStep::CleanUp`] (the clean up reads its start and end lines: `sent_at`,
/// `start_may_have_run`), and each record of it is cleaned up (`cleaned_at`), or it has none. A
/// kept worktree (`kept_at`, `cleaned_at` none) keeps its Item's history whole. A live Item is
/// never trimmed: it still reads its old lines. The newest lines stay, and the lines those
/// reads need are the newest; each claim line stays too, so an Item a new batch reads again
/// still reads as claimed (final review I1).
pub(crate) fn trim_ended_histories(state: &mut HudState) {
    let records = &state.session_logs;
    for (id, item) in &mut state.items {
        if over(records, id, item) {
            // A claim line stays (final review I1): an Item that comes back reads it
            // (`carry::first_start_again`, `claim::ran_to_the_move`), and there are few.
            item.history.trim_ended(super::claim::is_claim_line);
        }
    }
}

/// Whether Item `id` is over for good: it [`ended`], has no live Worker, is no longer in
/// [`FlowStep::CleanUp`] and each of its `records` is cleaned up (`cleaned_at`), or it has none.
/// A kept worktree (`kept_at`, `cleaned_at` none) is not over. The one predicate of the trim of
/// an ended history ([`trim_ended_histories`], Task 4) and of the archive (`archive::due`,
/// Task 5): both read what the clean up leaves, so neither may run before it ends.
#[must_use]
pub(crate) fn over(records: &[SessionLogs], id: &ItemId, item: &Item) -> bool {
    ended(item)
        && !has_live_worker(item)
        && item.step != Some(FlowStep::CleanUp)
        && records
            .iter()
            .filter(|record| record.item == *id)
            .all(|record| record.cleaned_at.is_some())
}

/// Whether `item` ended: Done, Skipped or left blocked (its card's "Leave it blocked").
#[must_use]
pub(crate) fn ended(item: &Item) -> bool {
    matches!(item.class, Class::Done | Class::Skipped) || item.left_blocked
}

/// The helper stage folders the clean up of Item `item`'s worktree `name` removes once it
/// removed the worktree (Ruling R1 of bounded resources): each its record names, less those a
/// later record of the same Item whose clean up has not landed names too. A folder two records
/// name (the design Agent's copies, `design-<item>`, which the Worker's design check reads) goes
/// with the last record that still names it, so the Worker never loses its copies to the
/// Agent's clean up. The records are in the order they were made.
#[must_use]
pub fn stages_of(state: &HudState, item: &ItemId, name: &WorkerName) -> Vec<String> {
    let records: Vec<&SessionLogs> = state
        .session_logs
        .iter()
        .filter(|record| record.item == *item)
        .collect();
    let Some(at) = records
        .iter()
        .position(|record| record.name == name.as_str())
    else {
        return Vec::new();
    };
    let later = &records[at + 1..];
    records[at]
        .stages
        .iter()
        .filter(|stage| {
            !later
                .iter()
                .any(|record| record.cleaned_at.is_none() && record.stages.contains(stage))
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::examples::{at, item_id};
    use crate::domain::item::{Worker, WorkerState};

    const HEAD: &str = "5151515151515151515151515151515151515151";

    fn name() -> WorkerName {
        WorkerName::new("gh-21").unwrap()
    }

    const WORKTREE: &str = "/code/demo/.claude/worktrees/gh-21";

    /// gh-21's facts for status lines `files` and `commits`, with no numstat read.
    fn facts(files: &[String], commits: u32) -> CleanUpFacts {
        facts_of(&name(), WORKTREE, files, None, commits)
    }

    fn file(path: &str, change: FileChange, lines: Option<u32>) -> CleanUpFile {
        CleanUpFile {
            path: path.to_owned(),
            change,
            lines,
        }
    }

    /// Task 12, board 6.2: each porcelain line is a file in plain facts.
    #[test]
    fn the_files_read_in_plain_facts() {
        let status = " M orders/List.tsx\n?? scratch/notes.md\n D old.ts\nR  a.ts -> b.ts";
        assert_eq!(
            files_of(status, Some("9\t5\torders/List.tsx")),
            (
                vec![
                    file("orders/List.tsx", FileChange::Changed, Some(14)),
                    file("scratch/notes.md", FileChange::New, None),
                    file("old.ts", FileChange::Deleted, None),
                    file("b.ts", FileChange::Renamed, None),
                ],
                0
            )
        );
        assert_eq!(
            files_of("D  gone.rs\nMM both.rs\nA  added.rs", None),
            (
                vec![
                    file("gone.rs", FileChange::Deleted, None),
                    file("both.rs", FileChange::Changed, None),
                    file("added.rs", FileChange::Changed, None),
                ],
                0
            )
        );
    }

    #[test]
    fn a_binary_or_unread_count_is_none() {
        let status = " M logo.png\n M src/lib.rs";
        assert_eq!(
            files_of(status, Some("-\t-\tlogo.png\n3\t0\tsrc/lib.rs\n")).0,
            [
                file("logo.png", FileChange::Changed, None),
                file("src/lib.rs", FileChange::Changed, Some(3)),
            ]
        );
        assert_eq!(
            files_of(status, None).0,
            [
                file("logo.png", FileChange::Changed, None),
                file("src/lib.rs", FileChange::Changed, None),
            ]
        );
    }

    #[test]
    fn fifty_one_files_carry_fifty_and_one_more() {
        let status: Vec<String> = (1..=51).map(|n| format!("?? file-{n}.txt")).collect();
        let (files, more) = files_of(&status.join("\n"), None);
        assert_eq!(files.len(), 50);
        assert_eq!(files[49], file("file-50.txt", FileChange::New, None));
        assert_eq!(more, 1);
    }

    #[test]
    fn the_clean_up_card_carries_its_facts() {
        let status = vec![
            " M orders/List.tsx".to_owned(),
            "?? scratch/notes.md".to_owned(),
        ];
        let asked = question(
            &item_id("acme-demo-21"),
            &name(),
            HEAD,
            &status,
            facts_of(&name(), WORKTREE, &status, Some("9\t5\torders/List.tsx"), 2),
            &at("2026-11-16T10:00:00.000Z"),
        );
        let Question::Choice { clean_up, .. } = &asked else {
            panic!("{asked:?}");
        };
        assert_eq!(
            clean_up.as_ref(),
            Some(&CleanUpFacts {
                worker: "gh-21".to_owned(),
                worktree: WORKTREE.to_owned(),
                files: vec![
                    file("orders/List.tsx", FileChange::Changed, Some(14)),
                    file("scratch/notes.md", FileChange::New, None),
                ],
                more: 0,
                commits: 2,
            })
        );
    }

    /// Task 12: the facts change none of the card's words.
    #[test]
    fn its_words_are_unchanged() {
        let status = vec![
            " M orders/List.tsx".to_owned(),
            "?? scratch/notes.md".to_owned(),
        ];
        let asked = question(
            &item_id("acme-demo-21"),
            &name(),
            HEAD,
            &status,
            facts(&status, 2),
            &at("2026-11-16T10:00:00.000Z"),
        );
        let Question::Choice {
            question: text,
            recommended,
            evidence,
            options,
            draft,
            merge,
            ..
        } = &asked
        else {
            panic!("{asked:?}");
        };
        assert_eq!(
            text,
            "gh-21's worktree holds changes that are not in the PR. Keep or remove?"
        );
        assert_eq!(recommended.as_deref(), Some("Keep"));
        assert_eq!(
            evidence,
            " M orders/List.tsx\n?? scratch/notes.md\n2 commits not in 515151515151"
        );
        assert_eq!(options, &["Keep", "Remove"]);
        assert_eq!(draft, &None);
        assert_eq!(merge, &None);
    }

    /// Task 12: the job's facts land on a not-pushed outcome only.
    #[test]
    fn the_jobs_reads_land_on_a_not_pushed_outcome() {
        assert_eq!(
            judge("?? notes.md", Some(0), (&[], None))
                .read_in(Path::new(WORKTREE), Some("1\t0\tx".to_owned())),
            CleanUp::NotPushed {
                files: vec!["?? notes.md".to_owned()],
                commits: 0,
                numstat: Some("1\t0\tx".to_owned()),
                worktree: WORKTREE.to_owned(),
            }
        );
        assert_eq!(
            CleanUp::Removed.read_in(Path::new(WORKTREE), None),
            CleanUp::Removed
        );
        assert_eq!(numstat_argv(), ["git", "diff", "--numstat", "HEAD"]);
    }

    #[test]
    fn a_clean_worktree_at_the_pushed_head_is_removed() {
        assert_eq!(judge("", Some(0), (&[], None)), CleanUp::Removed);
        assert_eq!(judge("\n", Some(0), (&[], None)), CleanUp::Removed);
    }

    #[test]
    fn an_untracked_file_is_not_pushed() {
        assert_eq!(
            judge("?? notes.md\n M src/lib.rs\n", Some(0), (&[], None)),
            CleanUp::NotPushed {
                files: vec!["?? notes.md".to_owned(), " M src/lib.rs".to_owned()],
                commits: 0,
                numstat: None,
                worktree: String::new(),
            }
        );
    }

    /// P1 Task 16, spec §5.6: an ignored file the agent changed is work git never pushes; the
    /// card shows it as a new file.
    #[test]
    fn an_ignored_file_is_work_that_is_not_pushed() {
        let status = "!! .env.local\n!! node_modules/\n";
        assert_eq!(
            judge(status, Some(0), (&[], None)),
            CleanUp::NotPushed {
                files: vec!["!! .env.local".to_owned()],
                commits: 0,
                numstat: None,
                worktree: String::new(),
            }
        );
        assert_eq!(
            files_of("!! .env.local", None).0,
            [file(".env.local", FileChange::New, None)]
        );
    }

    /// Ruling R44: an ignored folder git lists whole (install output, a build cache) is not
    /// counted; an untracked folder's files are, one by one.
    #[test]
    fn an_ignored_folder_alone_asks_nothing() {
        assert_eq!(
            judge("!! node_modules/\n!! target/\n", Some(0), (&[], None)),
            CleanUp::Removed
        );
        assert!(matches!(
            judge("?? notes/a.md\n", Some(0), (&[], None)),
            CleanUp::NotPushed { .. }
        ));
    }

    /// Issue #114: a file a build tool writes again on every run (`next-env.d.ts`,
    /// `*.tsbuildinfo`, anything under `node_modules` or `.turbo`), untracked or ignored, asks
    /// nothing; the same file tracked and changed still asks, and so does any other file.
    #[test]
    fn a_generated_file_asks_nothing() {
        let status = "?? next-env.d.ts\n!! tsconfig.tsbuildinfo\n!! apps/web/next-env.d.ts\n\
                      !! packages/ui/tsconfig.build.tsbuildinfo\n?? .turbo/turbo-build.log\n\
                      ?? apps/web/node_modules/.cache/x.json\n";
        assert_eq!(judge(status, Some(0), (&[], None)), CleanUp::Removed);
        assert_eq!(
            judge(
                " M next-env.d.ts\n?? next-env.d.ts.bak\n?? notes.tsbuildinfo.md\n",
                Some(0),
                (&[], None)
            ),
            CleanUp::NotPushed {
                files: vec![
                    " M next-env.d.ts".to_owned(),
                    "?? next-env.d.ts.bak".to_owned(),
                    "?? notes.tsbuildinfo.md".to_owned(),
                ],
                commits: 0,
                numstat: None,
                worktree: String::new(),
            }
        );
        assert!(matches!(
            judge("?? next-env.d.ts\n", Some(1), (&[], None)),
            CleanUp::NotPushed { commits: 1, .. }
        ));
    }

    /// P1 Task 16, Ruling R31: the Setup's files to copy (a file, a folder's files) are put in
    /// on purpose, never work that is not pushed; anything else still counts, another file
    /// beside one of them too.
    #[test]
    fn a_copied_file_is_not_counted() {
        let copied = [".env".to_owned(), "config/local/".to_owned()];
        assert_eq!(
            judge(
                "!! .env\n!! config/local/a.json\n?? config/local/b.json\n",
                Some(0),
                (&copied, None)
            ),
            CleanUp::Removed
        );
        assert_eq!(
            judge("!! .env\n!! .env.local\n", Some(0), (&copied, None)),
            CleanUp::NotPushed {
                files: vec!["!! .env.local".to_owned()],
                commits: 0,
                numstat: None,
                worktree: String::new(),
            }
        );
        assert!(matches!(
            judge(
                "?? secrets/b.txt\n",
                Some(0),
                (&["secrets/.env".to_owned()], None)
            ),
            CleanUp::NotPushed { .. }
        ));
    }

    /// Ruling R46 (review I2): with the ignored files the agent left at its last checks run, an
    /// ignored file counts only when it is one of them: a `.eslintcache` the checks wrote asks
    /// nothing, a `.env.local` the agent wrote before its end asks. Untracked and changed files
    /// count as before.
    #[test]
    fn only_the_agents_ignored_files_count() {
        let status = "!! .eslintcache\n!! .env.local\n!! coverage/\n";
        let agents = [".env.local".to_owned()];
        assert_eq!(
            judge(status, Some(0), (&[], Some(&agents))),
            CleanUp::NotPushed {
                files: vec!["!! .env.local".to_owned()],
                commits: 0,
                numstat: None,
                worktree: String::new(),
            }
        );
        assert_eq!(
            judge("!! .eslintcache\n", Some(0), (&[], Some(&[]))),
            CleanUp::Removed
        );
        assert!(matches!(
            judge("?? notes.md\n!! .eslintcache\n", Some(0), (&[], Some(&[]))),
            CleanUp::NotPushed { files, .. } if files == ["?? notes.md"]
        ));
    }

    /// The ignored files (never a folder) of a status read, unquoted, as `judge` reads them.
    #[test]
    fn a_status_reads_its_ignored_files() {
        assert_eq!(
            ignored_files(
                "!! .env.local\n!! node_modules/\n?? a.md\n!! \"caf\\303\\251\"\n M b.rs\n"
            ),
            [".env.local", "caf\\303\\251"]
        );
    }

    /// Ruling R46 over two runs (review I2): what a run's commands wrote (after its last command,
    /// not before its first) is the engine's; at the next run it is no file of the agent's, so
    /// the checks' own `.eslintcache` never asks after a fix round. A file the agent wrote
    /// between the runs is its own.
    #[test]
    fn what_the_engines_runs_wrote_is_never_the_agents() {
        let gh_21 = name();
        let first = IgnoredAtChecks::after(
            None,
            &gh_21,
            Some(&IgnoredRead {
                before: vec![".env.local".to_owned()],
                after: Some(vec![".env.local".to_owned(), ".eslintcache".to_owned()]),
            }),
        );
        assert_eq!(first.agents, [".env.local"]);
        assert_eq!(first.engines, [".eslintcache"]);

        let second = IgnoredAtChecks::after(
            Some(&first),
            &gh_21,
            Some(&IgnoredRead {
                before: vec![
                    ".env.local".to_owned(),
                    ".eslintcache".to_owned(),
                    "notes.log".to_owned(),
                ],
                after: None,
            }),
        );
        assert_eq!(second.agents, [".env.local", "notes.log"]);
        assert_eq!(second.engines, [".eslintcache"]);
        assert_eq!(
            IgnoredAtChecks::agents_of(Some(&second), &gh_21),
            Some(&second.agents[..])
        );

        // Another worktree's list is none of this one's: its ignored files all count.
        let plan = WorkerName::new("gh-21-plan").unwrap();
        assert_eq!(IgnoredAtChecks::agents_of(Some(&second), &plan), None);
        let other = IgnoredAtChecks::after(
            Some(&first),
            &plan,
            Some(&IgnoredRead {
                before: vec![".eslintcache".to_owned()],
                after: None,
            }),
        );
        assert_eq!(other.agents, [".eslintcache"]);
        assert_eq!(other.engines, Vec::<String>::new());

        // A run that did not read them keeps the engine's files and trusts no list of the
        // agent's: every ignored file counts until a run reads them again.
        let unread = IgnoredAtChecks::after(Some(&second), &gh_21, None);
        assert!(unread.unsure);
        assert_eq!(unread.engines, [".eslintcache"]);
        assert_eq!(IgnoredAtChecks::agents_of(Some(&unread), &gh_21), None);
    }

    /// Past [`IGNORED_PATHS`] files of the agent's the list is not trusted: every ignored file
    /// counts again, as before Ruling R46 (nothing is ever removed on a list cut short).
    #[test]
    fn a_list_past_its_cap_counts_every_ignored_file() {
        let many: Vec<String> = (0..=IGNORED_PATHS).map(|k| format!("f{k}.log")).collect();
        let over = IgnoredAtChecks::after(
            None,
            &name(),
            Some(&IgnoredRead {
                before: many,
                after: None,
            }),
        );
        assert!(over.unsure);
        assert_eq!(over.agents, Vec::<String>::new());
        assert_eq!(IgnoredAtChecks::agents_of(Some(&over), &name()), None);
        assert_eq!(IgnoredAtChecks::agents_of(None, &name()), None);
    }

    /// P1 Task 16: a worktree's lines are its own, never those of a name it starts.
    #[test]
    fn a_line_names_one_worktree() {
        let (worker, plan) = (name(), WorkerName::new("gh-21-plan").unwrap());
        assert!(is_clean_up_line_of("cleaned up gh-21", &worker));
        assert!(!is_clean_up_line_of("cleaned up gh-21-plan", &worker));
        assert!(is_clean_up_line_of("would clean up gh-21-plan", &plan));
        assert!(failed_of("could not clean up gh-21: host down", &worker));
        assert!(!failed_of(
            "could not clean up gh-21-plan: host down",
            &worker
        ));
        assert!(is_clean_up_line_of(
            "kept the worktree of gh-21-plan",
            &plan
        ));
    }

    #[test]
    fn a_commit_past_the_pushed_head_is_not_pushed() {
        assert_eq!(
            judge("", Some(2), (&[], None)),
            CleanUp::NotPushed {
                files: Vec::new(),
                commits: 2,
                numstat: None,
                worktree: String::new(),
            }
        );
    }

    #[test]
    fn an_unread_head_is_never_removed() {
        assert_eq!(
            judge("", None, (&[], None)),
            CleanUp::NotPushed {
                files: Vec::new(),
                commits: 0,
                numstat: None,
                worktree: String::new(),
            }
        );
    }

    #[test]
    fn a_head_that_is_not_40_hex_gives_no_argv() {
        assert_eq!(
            ahead_argv(HEAD),
            Some(vec![
                "git".to_owned(),
                "rev-list".to_owned(),
                "--count".to_owned(),
                format!("{HEAD}..HEAD"),
            ])
        );
        for bad in [
            "",
            "515151515151",
            &format!("{HEAD}0"),
            &"g".repeat(40),
            "--all",
        ] {
            assert_eq!(ahead_argv(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_argvs_are_fixed() {
        assert_eq!(
            status_argv(),
            [
                "git",
                "status",
                "--porcelain=v1",
                "--ignored=matching",
                "--untracked-files=all"
            ]
        );
        assert_eq!(
            remove_argv(Path::new("/code/demo/.claude/worktrees/gh-21")),
            [
                "git",
                "worktree",
                "remove",
                "--force",
                "--force",
                "/code/demo/.claude/worktrees/gh-21"
            ]
        );
        assert_eq!(
            branch_argv(&name()),
            ["git", "branch", "-D", "worktree-gh-21"]
        );
        assert_eq!(PRUNE_ARGV, ["git", "worktree", "prune"]);
        assert_eq!(
            rm_argv("a1b2c3d4"),
            Some(owned(&["claude", "rm", "a1b2c3d4"]))
        );
        assert_eq!(rm_argv("-x"), None);
        assert!(branch_was_gone("error: branch 'worktree-gh-21' not found"));
        assert!(!branch_was_gone(
            "error: cannot delete branch 'worktree-gh-21'"
        ));
    }

    /// Fix round 1, minor 3: a card asked with no head read says so.
    #[test]
    fn a_card_with_no_head_says_the_head_is_not_known() {
        let asked = question(
            &item_id("acme-demo-21"),
            &name(),
            "",
            &[],
            facts(&[], 0),
            &at("2026-11-16T10:00:00.000Z"),
        );
        assert!(
            matches!(&asked, Question::Choice { evidence, .. }
                if evidence == "the PR's head is not known"),
            "{asked:?}"
        );
    }

    /// Fix round 1, minor 1: the gone worktree's branch is read from the clone.
    #[test]
    fn the_branch_reads_are_fixed() {
        assert_eq!(
            branch_ahead_argv(HEAD, "worktree-gh-21"),
            Some(vec![
                "git".to_owned(),
                "rev-list".to_owned(),
                "--count".to_owned(),
                format!("{HEAD}..worktree-gh-21"),
            ])
        );
        assert_eq!(branch_ahead_argv("515151515151", "worktree-gh-21"), None);
        assert_eq!(
            has_branch_argv("worktree-gh-21"),
            [
                "git",
                "rev-parse",
                "--verify",
                "--quiet",
                "refs/heads/worktree-gh-21"
            ]
        );
        assert_eq!(EXISTS_ARGV, ["git", "--version"]);
    }

    /// Issue #89: the clean up deletes `claude`'s branch, the pattern's and the Worker's own,
    /// each once.
    #[test]
    fn the_clean_up_deletes_each_branch_once() {
        let deletes = |branch: &str, own: Option<&str>| -> Vec<String> {
            delete_argvs(&name(), branch, own)
                .into_iter()
                .map(|argv| argv.join(" "))
                .collect()
        };
        assert_eq!(
            deletes("worktree-gh-21", None),
            ["git branch -D worktree-gh-21"]
        );
        assert_eq!(
            deletes("fix/21-settings", Some("fix/21-settings")),
            [
                "git branch -D worktree-gh-21",
                "git branch -D fix/21-settings"
            ]
        );
        assert_eq!(
            deletes("fix/21-settings", Some("mine")),
            [
                "git branch -D worktree-gh-21",
                "git branch -D fix/21-settings",
                "git branch -D mine"
            ]
        );
    }

    /// Issue #89: the Worker's worktree is on the Item's own branch when the pattern named it;
    /// a planner's worktree, and an Item with no name, keep `worktree-<name>`.
    #[test]
    fn the_worktree_branch_is_the_items_own_name_for_its_worker_only() {
        let mut item = crate::domain::carry::examples::item("acme/demo", 21, "todo");
        assert_eq!(branch_of(Some(&item), &name()), "worktree-gh-21");
        item.branch = Some("fix/21-settings".to_owned());
        assert_eq!(branch_of(Some(&item), &name()), "fix/21-settings");
        let planner = WorkerName::new("gh-21-plan").unwrap();
        assert_eq!(branch_of(Some(&item), &planner), "worktree-gh-21-plan");
        assert_eq!(branch_of(None, &name()), "worktree-gh-21");
    }

    /// Final review 4 (a), Ruling F4: the Worker's own branch is read in its worktree, and only
    /// a real branch name goes: not a detached head, not `worktree-<name>` (its own step), not
    /// the clone's default branch, and nothing when the default branch did not read.
    #[test]
    fn only_the_workers_own_feature_branch_goes() {
        assert_eq!(
            CURRENT_BRANCH_ARGV,
            ["git", "rev-parse", "--abbrev-ref", "HEAD"]
        );
        assert_eq!(
            DEFAULT_BRANCH_ARGV,
            [
                "git",
                "symbolic-ref",
                "--quiet",
                "--short",
                "refs/remotes/origin/HEAD"
            ]
        );
        assert_eq!(default_branch_of("origin/main\n"), Some("main".to_owned()));
        assert_eq!(default_branch_of("main\n"), None);
        assert_eq!(default_branch_of(""), None);
        let main = Some("main");
        assert_eq!(
            own_branch("fix/settings-21\n", &name(), main),
            Some("fix/settings-21".to_owned())
        );
        for read in ["HEAD\n", "worktree-gh-21\n", "main\n", "", "-x\n", "a..b\n"] {
            assert_eq!(own_branch(read, &name(), main), None, "{read:?}");
        }
        assert_eq!(own_branch("fix/settings-21\n", &name(), None), None);
        assert_eq!(
            own_branch_argv("fix/settings-21"),
            ["git", "branch", "-D", "fix/settings-21"]
        );
    }

    /// Final review 4 (b), Ruling F4: the pushed head is fetched by its full oid only.
    #[test]
    fn the_fetch_of_the_pushed_head_is_fixed() {
        assert_eq!(
            fetch_argv(HEAD),
            Some(vec![
                "git".to_owned(),
                "fetch".to_owned(),
                "--quiet".to_owned(),
                "--no-tags".to_owned(),
                "origin".to_owned(),
                HEAD.to_owned(),
            ])
        );
        for bad in ["", "515151515151", "--all", &"g".repeat(40)] {
            assert_eq!(fetch_argv(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_question_reads_as_written() {
        let files: Vec<String> = (1..=12).map(|n| format!("?? file-{n}.txt")).collect();
        let asked = question(
            &item_id("acme-demo-21"),
            &name(),
            HEAD,
            &files,
            facts(&files, 3),
            &at("2026-11-16T10:00:00.000Z"),
        );
        let Question::Choice {
            item,
            question: text,
            recommended,
            evidence,
            options,
            ..
        } = &asked
        else {
            panic!("a choice: {asked:?}");
        };
        assert_eq!(item.as_ref(), Some(&item_id("acme-demo-21")));
        assert_eq!(
            text,
            "gh-21's worktree holds changes that are not in the PR. Keep or remove?"
        );
        assert_eq!(recommended.as_deref(), Some("Keep"));
        assert_eq!(options, &["Keep", "Remove"]);
        let lines: Vec<&str> = evidence.lines().collect();
        assert_eq!(lines.len(), 11, "{evidence}");
        assert_eq!(lines[0], "?? file-1.txt");
        assert_eq!(lines[9], "?? file-10.txt");
        assert_eq!(lines[10], "3 commits not in 515151515151");
        assert_eq!(prefix(&item_id("acme-demo-21")), "clean-up-acme-demo-21");
        assert!(is_clean_up(
            &QuestionId::new("clean-up-acme-demo-21").unwrap(),
            &asked
        ));
        let no_commits = question(
            &item_id("acme-demo-21"),
            &name(),
            HEAD,
            &files[..1],
            facts(&files[..1], 0),
            &at("2026-11-16T10:00:00.000Z"),
        );
        assert!(
            matches!(&no_commits, Question::Choice { evidence, .. } if evidence == "?? file-1.txt")
        );
    }

    #[test]
    fn the_lines_read_as_written() {
        assert_eq!(cleaned_up(&name()), "cleaned up gh-21");
        assert_eq!(kept(&name()), "kept the worktree of gh-21");
        assert_eq!(
            could_not(&name(), "git status did not read"),
            "could not clean up gh-21: git status did not read"
        );
        assert_eq!(would_clean_up(&name()), "would clean up gh-21");
        for line in [
            cleaned_up(&name()),
            kept(&name()),
            could_not(&name(), "x"),
            would_clean_up(&name()),
        ] {
            assert!(is_clean_up_line(&line), "{line}");
        }
        assert!(!is_clean_up_line("merged"));
    }

    /// The HUD's history reads these leads (`historyWords.ts`, Ruling 2-R6) from the shared
    /// `fixtures/hud-lines.json`; a "could not " line of any step reads as a failure.
    #[test]
    fn the_history_leads_are_the_engines() {
        let lines: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/hud-lines.json")).unwrap();
        let lead = |key: &str| {
            lines[key]
                .as_str()
                .unwrap_or_else(|| panic!("{key}"))
                .to_owned()
        };
        assert_eq!(
            format!("{}{}", lead("cleanedUp"), name()),
            cleaned_up(&name())
        );
        assert_eq!(
            format!("{}{}", lead("keptTheWorktree"), name()),
            kept(&name())
        );
        assert!(could_not(&name(), "x").starts_with(&lead("couldNot")));
    }

    /// Final review 2: the clean-up card shows "the PR's head is not known" from its evidence
    /// (`cleanUpCard.ts`), by the line `fixtures/hud-lines.json` shares.
    #[test]
    fn the_card_reads_the_head_not_known_line_the_engine_writes() {
        let lines: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/hud-lines.json")).unwrap();
        assert_eq!(lines["headNotKnown"].as_str(), Some(HEAD_NOT_KNOWN));
    }

    #[test]
    fn a_remote_remove_is_refused_and_keep_is_not() {
        let card = QuestionId::new("clean-up-acme-demo-21-2").unwrap();
        assert!(refuses_remotely(&card, "Remove"));
        assert!(refuses_remotely(&card, " remove "));
        assert!(!refuses_remotely(&card, "Keep"));
        let other = QuestionId::new("acme-demo-21-1").unwrap();
        assert!(!refuses_remotely(&other, "Remove"));
    }

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
    const TREE: &str = "fedcba9876543210fedcba9876543210";

    /// Fact F11 a, the real tool's words (its "…" parts are not known).
    fn unpushed_refusal(id: &str) -> String {
        format!(
            "kept {id} — its worktree is still at “/code/demo/.claude/worktrees/gh-21”\n1 \
             unpushed commit on “worktree-gh-21”: 0123456 “settings”. It exists on no remote, \
             …\npush it and run 'claude rm {id}' again, or discard the worktree and its \
             commits: claude rm {id} --discard-unpushed {SHA}@{TREE}\n"
        )
    }

    /// Fact F11 b, the real tool's words.
    fn uncommitted_refusal(id: &str) -> String {
        format!(
            "kept {id} — … The worktree has uncommitted changes. Deleting it would lose \
             them.\ncommit or stash them and run 'claude rm {id}' again, or remove the session \
             from 'claude agents' (ctrl+x twice) to discard them\n"
        )
    }

    /// User-flow P2 Task 10 (fact F11): each `claude rm` answer reads as what clears it; the
    /// discard value only from this id's own `--discard-unpushed` and only in F11's shape.
    #[test]
    fn an_rm_answer_reads_the_real_refusals() {
        assert_eq!(
            rm_answer("job-1", Some(0), "removed job-1\n"),
            RmAnswer::Removed
        );
        assert_eq!(
            rm_answer("job-1", Some(1), "No job matching job-1\n"),
            RmAnswer::Gone
        );
        assert_eq!(
            rm_answer("job-1", Some(1), &unpushed_refusal("job-1")),
            RmAnswer::Unpushed {
                discard: format!("{SHA}@{TREE}")
            }
        );
        assert_eq!(
            rm_answer("job-1", Some(1), &uncommitted_refusal("job-1")),
            RmAnswer::Uncommitted
        );
        let restarting = "kept job-1 — the session may be restarting.\n";
        assert_eq!(
            rm_answer("job-1", Some(1), restarting),
            RmAnswer::Other("kept job-1 — the session may be restarting.".to_owned())
        );
        // Another id's value, or a value out of F11's shape, is never sent.
        let other = unpushed_refusal("job-2");
        assert!(matches!(
            rm_answer("job-1", Some(1), &other),
            RmAnswer::Other(_)
        ));
        let flag = unpushed_refusal("job-1").replace(&format!("{SHA}@{TREE}"), "--force");
        assert!(matches!(
            rm_answer("job-1", Some(1), &flag),
            RmAnswer::Other(_)
        ));
    }

    /// Review minor (Ruling R34): the refusal quotes the agent's commit message, so text the
    /// agent wrote never shapes the answer: the value is the tool's own suggestion, its last
    /// `--discard-unpushed`, and "No job matching" counts only as the first line.
    #[test]
    fn a_commit_message_never_shapes_the_answer() {
        let planted = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa@bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let message = format!("run claude rm job-1 --discard-unpushed {planted}");
        let quoting = unpushed_refusal("job-1").replace("“settings”", &format!("“{message}”"));
        assert_eq!(
            rm_answer("job-1", Some(1), &quoting),
            RmAnswer::Unpushed {
                discard: format!("{SHA}@{TREE}")
            }
        );
        let gone = unpushed_refusal("job-1").replace("“settings”", "“No job matching x”");
        assert!(
            matches!(
                rm_answer("job-1", Some(1), &gone),
                RmAnswer::Unpushed { .. }
            ),
            "{gone}"
        );
        // The fake's "No job matching" stays the first line of a row that is not there.
        assert_eq!(
            rm_answer("job-1", Some(1), "No job matching job-1\n"),
            RmAnswer::Gone
        );
    }

    #[test]
    fn the_row_argvs_are_fixed() {
        let value = format!("{SHA}@{TREE}");
        assert_eq!(
            discard_argv("job-1", &value).unwrap(),
            [
                "claude",
                "rm",
                "job-1",
                "--discard-unpushed",
                value.as_str()
            ]
        );
        assert_eq!(discard_argv("job-1", "--all"), None);
        assert_eq!(discard_argv("-x", &value), None);
        assert_eq!(RESET_ARGV, ["git", "reset", "--hard"]);
        assert_eq!(CLEAN_ARGV, ["git", "clean", "-fdx"]);
        assert_eq!(CLONE_HEAD_ARGV, ["git", "rev-parse", "--verify", "HEAD"]);
        assert_eq!(
            hardened(
                RESET_ARGV.map(str::to_owned).to_vec(),
                Path::new("/home/me/.local/share/jarvis-app/no-hooks")
            ),
            [
                "git",
                "-c",
                "core.hooksPath=/home/me/.local/share/jarvis-app/no-hooks",
                "-c",
                "core.fsmonitor=false",
                "reset",
                "--hard"
            ]
        );
        assert_eq!(
            hardened(owned(&["claude", "rm", "job-1"]), Path::new("/h")),
            ["claude", "rm", "job-1"]
        );
        assert_eq!(
            rm_refused("job-1", "kept job-1 — the session may be restarting."),
            "claude rm job-1 refused: kept job-1 — the session may be restarting."
        );
    }

    /// A record of acme-demo-21's worktree `name` with `stages`, closed when `cleaned`.
    fn record(item: &str, name: &str, stages: &[&str], cleaned: bool) -> SessionLogs {
        serde_json::from_value(serde_json::json!({
            "item": item, "repo": "acme/demo", "name": name, "sessions": [],
            "stages": stages, "cleanedAt": cleaned.then_some(1_u64)
        }))
        .unwrap()
    }

    /// Ruling R1 of bounded resources: the design copies the Agent's and the Worker's records both
    /// name go with the last record that still names them, so the Agent's clean up never takes
    /// the Worker's copies; a folder one record alone names goes with it.
    #[test]
    fn a_stage_two_records_name_goes_with_the_last() {
        let id = item_id("acme-demo-21");
        let design = WorkerName::new("gh-21-design").unwrap();
        let mut state = HudState {
            session_logs: vec![
                record(
                    "acme-demo-21",
                    "gh-21-design",
                    &["design-acme-demo-21"],
                    false,
                ),
                record(
                    "acme-demo-21",
                    "gh-21",
                    &["plan-acme-demo-21", "design-acme-demo-21"],
                    false,
                ),
                record("acme-demo-22", "gh-22", &["design-acme-demo-21"], false),
            ],
            ..HudState::default()
        };

        assert_eq!(stages_of(&state, &id, &design), Vec::<String>::new());
        assert_eq!(
            stages_of(&state, &id, &name()),
            ["plan-acme-demo-21", "design-acme-demo-21"]
        );
        // The Worker's clean up landed first, or was kept and then closed: the Agent's takes it.
        state.session_logs[1].cleaned_at = Some(1);
        assert_eq!(stages_of(&state, &id, &design), ["design-acme-demo-21"]);
        assert_eq!(
            stages_of(&state, &id, &WorkerName::new("gh-21-plan").unwrap()),
            Vec::<String>::new(),
            "no record, no folder"
        );
    }

    /// An Item of class `class` with 600 history lines (keys 1 to 600).
    fn long(class: &str) -> Item {
        let mut it = crate::domain::carry::examples::item("acme/demo", 1, class);
        it.history = (1..=600_u64)
            .map(|at| (at, format!("line {at}")))
            .collect::<std::collections::BTreeMap<_, _>>()
            .into();
        it
    }

    fn trimmed(state: &mut HudState) -> usize {
        trim_ended_histories(state);
        state.items[&item_id("acme-demo-1")].history.len()
    }

    /// Only an ended Item whose clean up is over loses old lines; a live Item, one whose clean up
    /// still runs, one with a live Worker and one with an open record never do.
    #[test]
    fn a_live_items_history_is_never_trimmed() {
        let id = item_id("acme-demo-1");
        for class in ["todo", "blocked", "in-review", "chained"] {
            let mut state = HudState::default();
            state.items.insert(id.clone(), long(class));
            assert_eq!(trimmed(&mut state), 600, "{class}");
        }

        let mut open = HudState::default();
        open.items.insert(id.clone(), long("done"));
        open.session_logs = vec![
            record("acme-demo-1", "gh-1", &[], true),
            record("acme-demo-1", "gh-1-design", &[], false),
        ];
        assert_eq!(trimmed(&mut open), 600, "a record not cleaned up");
        open.session_logs[1].cleaned_at = Some(2);
        assert_eq!(trimmed(&mut open), 500, "every record cleaned up");

        let mut cleaning = HudState::default();
        let mut it = long("skipped");
        it.step = Some(FlowStep::CleanUp);
        cleaning.items.insert(id.clone(), it);
        assert_eq!(trimmed(&mut cleaning), 600, "still in its clean up step");
        cleaning.items.get_mut(&id).unwrap().step = None;
        assert_eq!(trimmed(&mut cleaning), 500);

        let mut working = HudState::default();
        let mut it = long("done");
        it.worker = Some(Worker::new(WorkerState::Working, None));
        working.items.insert(id.clone(), it);
        assert_eq!(trimmed(&mut working), 600, "a live Worker");
    }

    /// Ended is Done, Skipped or left blocked; an Item with no record at all is trimmed.
    #[test]
    fn an_ended_item_with_no_record_or_a_closed_one_is_trimmed() {
        let id = item_id("acme-demo-1");
        for (class, left_blocked) in [("done", false), ("skipped", false), ("blocked", true)] {
            let mut state = HudState::default();
            let mut it = long(class);
            it.left_blocked = left_blocked;
            state.items.insert(id.clone(), it);
            assert_eq!(trimmed(&mut state), 500, "{class}");
            let history = &state.items[&id].history;
            assert_eq!(history.keys().next(), Some(&101));
        }
        let mut kept = HudState::default();
        kept.items.insert(id.clone(), long("done"));
        let mut record = record("acme-demo-1", "gh-1", &[], false);
        record.kept_at = Some(1);
        kept.session_logs = vec![record];
        assert_eq!(trimmed(&mut kept), 600, "a kept worktree keeps the history");
    }

    /// The leftovers: the records of an ended Item (Done, Skipped, left blocked, or gone) whose
    /// clean up never landed and that no Keep kept; never a live Item's.
    #[test]
    fn the_leftovers_are_the_open_records_of_ended_items() {
        use crate::domain::carry::examples::item;
        let mut state = HudState::default();
        for (n, class) in [
            (1, "done"),
            (2, "skipped"),
            (3, "blocked"),
            (4, "blocked"),
            (5, "todo"),
        ] {
            let mut it = item("acme/demo", n, class);
            it.left_blocked = n == 4;
            state.items.insert(item_id(&format!("acme-demo-{n}")), it);
        }
        let mut kept = record("acme-demo-1", "gh-1-plan", &[], false);
        kept.kept_at = Some(1);
        state.session_logs = vec![
            record("acme-demo-1", "gh-1", &[], false),
            kept,
            record("acme-demo-1", "gh-1-design", &[], true),
            record("acme-demo-2", "gh-2", &[], false),
            record("acme-demo-3", "gh-3", &[], false),
            record("acme-demo-4", "gh-4", &[], false),
            record("acme-demo-5", "gh-5", &[], false),
            record("acme-demo-6", "gh-6", &[], false),
        ];

        let names: Vec<String> = leftovers(&state)
            .into_iter()
            .map(|(_, name)| name.as_str().to_owned())
            .collect();

        assert_eq!(names, ["gh-1", "gh-2", "gh-4", "gh-6"]);
    }
}
