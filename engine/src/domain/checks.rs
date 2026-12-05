//! The Checks step (user-flow spec §6.2 step 8, §10 rules 6 and 10; P1 Task 9): which
//! repository commands run on a Worker's change ([`commands_for`]: the install first, then the
//! whole repository's Checks, then those of each Part the diff touches, each command once),
//! what one run came to ([`ChecksResult`]), and the words of its history lines, of its fix
//! round's text and of its block reasons, with the reads of an Item's history the rule needs
//! (its rounds, the commit its checks run at, what comes after a pass).
//!
//! Pure. The rule that sends a run and takes its outcome is `rules`' (`Work::RunChecks`,
//! `WorkOutcome::ChecksRan`); `work::checks` runs the commands on the clone's host, in the
//! Worker's worktree, under the agent's session lock.

use std::time::Duration;

use super::item::Item;
use super::repo_setup::{Command, ResolvedSetup};
use super::worker::{WorkerResult, fixed_line, ready_line, sha12};

/// How long one command may run before its process group is killed.
pub const CHECK_TIMEOUT: Duration = Duration::from_mins(20);

/// How many fix rounds a failing check gets in the same session before its one escalation
/// (§10 rule 6, step 8's "fix rounds (3)").
pub const FIX_ROUNDS: usize = 3;

/// How many of a failed command's last lines its fix round carries.
pub const TAIL_LINES: usize = 120;

/// The history line, and the step's word, of a Setup with no Check: nothing runs, and the
/// Item goes on.
pub const NO_CHECKS_SET: &str = "no checks set: nothing tested this change";

/// The MERGE? card's sentence when the Setup has no Check and no way to run the app (§5.3).
pub const NOTHING_TESTED: &str = "Nothing tested this change.";

/// The lead of the line a pass writes: "checks passed at <sha12>".
pub const CHECKS_PASSED: &str = "checks passed at ";

/// The lead of the line a fail writes: "check failed: <command> (round <n>)".
pub const CHECK_FAILED: &str = "check failed: ";

/// The lead of an Item's `next` while its checks run: "runs the checks at <sha12>".
pub const RUNS_THE_CHECKS: &str = "runs the checks at ";

/// The lead of the block after the fix rounds and the escalation: "checks still fail:
/// <command>".
pub const CHECKS_STILL_FAIL: &str = "checks still fail: ";

/// The lead of the block of a run that could not run a command: "checks did not run:
/// <reason>".
pub const CHECKS_DID_NOT_RUN: &str = "checks did not run: ";

/// The line a `retry` of a checks block writes: the rounds count again from it.
pub const CHECKS_AGAIN: &str = "retried from the HUD: checks again";

/// How many paths with changes not committed a commit fix round names.
pub const DIRTY_PATHS: usize = 20;

/// The lead of the line a `qa-serve:` message writes: "qa-serve sent at <sha12>". Since the
/// engine runs the QA server (bounded resources, Task 11) only an old store holds it for the
/// QA's first serve.
pub const QA_SERVE_SENT: &str = "qa-serve sent at ";

/// The lead of the line of an engine's QA server that did not start again (an engine restart,
/// a restart from the QA card) while its Item is still in its QA: "the QA server did not start
/// again: <reason>".
pub const QA_SERVER_NOT_AGAIN: &str = "the QA server did not start again: ";

/// The lead of the line the answer of a QA card writes while the engine runs the QA server
/// (bounded resources Task 11, ruling R19): "QA answered at <sha12>" ([`qa_answered_line`]).
pub const QA_ANSWERED: &str = "QA answered at ";

/// The lead of the line the engine's QA server start writes: "QA server starts at <sha12>"
/// ([`qa_server_line`]).
pub const QA_SERVER_STARTS: &str = "QA server starts at ";

/// An Item's `next` when the write guard held the checks' next step (a fix round's resume, a
/// `qa-serve:` message): the checks no longer run, and a `retry` once the guard is off runs
/// them again.
pub const HELD_BY_THE_GUARD: &str = "the write guard is on: the checks' next step is not sent";

/// The lead of the line of the checks' one escalation (Ruling R29): "escalated for the
/// checks: <what>". The session it starts counts its own rounds.
pub const ESCALATED_FOR_THE_CHECKS: &str = "escalated for the checks: ";

/// The lead of the line of a QA the Item cannot get though its repository runs a dev server:
/// "QA skipped: <reason>".
pub const QA_SKIPPED: &str = "QA skipped: ";

/// What a fail of the commit check names in place of a command: the worktree was not at the
/// agent's commit, or held changes not committed.
pub const UNCOMMITTED: &str = "uncommitted work";

/// What one run of the checks came to, at the commit the agent named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChecksResult {
    /// Every command exited 0.
    Passed,
    /// A command exited non-zero: the agent can fix it.
    Failed {
        /// The command, as its text.
        command: String,
        /// Its exit code; none when a signal ended it.
        code: Option<i32>,
        /// The end of its output (stdout and stderr as read; at most 16 KiB).
        tail: String,
    },
    /// The worktree's `HEAD` is not the agent's commit, or a tracked file holds changes not
    /// committed: nothing ran, and the agent commits its work. An untracked file is not a
    /// change (a check's or an install's output, a file to copy).
    Uncommitted {
        /// The worktree's `HEAD` (12 characters).
        head: String,
        /// The tracked paths with changes not committed (at most [`DIRTY_PATHS`]).
        dirty: Vec<String>,
    },
    /// A command could not run at all, which no fix round fixes: its program is not found, the
    /// host stayed down or was lost, the worktree is gone, it ran past [`CHECK_TIMEOUT`].
    NotRun(String),
}

/// The commands a change runs (§10 rule 10), in order: the Setup's install first when it sets
/// one; then the whole repository's Checks; then, for each Part one of the `changed` paths is
/// in ([`in_part`]: a nested Part and the Part around it both), its Checks. Each command once,
/// where it first comes. With no Check at all, none: the install alone tests nothing.
#[must_use]
pub fn commands_for(setup: &ResolvedSetup, changed: &[String]) -> Vec<Command> {
    let touched = setup
        .parts
        .value
        .iter()
        .filter(|part| changed.iter().any(|path| in_part(path, &part.path)));
    ordered(setup, touched)
}

/// The commands of every Part, as [`commands_for`] orders them: the run's fallback when the
/// diff did not read (a change is never let through untested for a read that failed).
#[must_use]
pub fn every_command(setup: &ResolvedSetup) -> Vec<Command> {
    ordered(setup, setup.parts.value.iter())
}

/// The install, the whole repository's Checks, then those of `parts`; each once. None with no
/// Check.
fn ordered<'a>(
    setup: &'a ResolvedSetup,
    parts: impl Iterator<Item = &'a super::repo_setup::Part>,
) -> Vec<Command> {
    let checks: Vec<&Command> = setup
        .checks
        .value
        .iter()
        .chain(parts.flat_map(|part| part.checks.iter()))
        .collect();
    if checks.is_empty() {
        return Vec::new();
    }
    let mut commands: Vec<Command> = Vec::new();
    for command in setup.install.value.iter().chain(checks) {
        if !commands.contains(command) {
            commands.push(command.clone());
        }
    }
    commands
}

/// Whether the changed `path` (relative to the root, `/` between folders) is in the Part at
/// `part` (its folder): the folder itself or below it, on `/` boundaries (`apps/web` holds
/// `apps/web/x.ts`, not `apps/website/x.ts`). A Part at the root (`""`, `.`) holds every path.
pub(crate) fn in_part(path: &str, part: &str) -> bool {
    let part = part.trim_start_matches("./").trim_end_matches('/');
    if part.is_empty() || part == "." {
        return true;
    }
    path == part
        || path
            .strip_prefix(part)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Whether `setup` has a Check, the whole repository's or a Part's.
#[must_use]
pub fn has_checks(setup: &ResolvedSetup) -> bool {
    !setup.checks.value.is_empty() || setup.parts.value.iter().any(|part| !part.checks.is_empty())
}

/// Whether nothing tests a change in `setup`'s repository (§5.3): no Check and no dev server
/// (the whole repository's or a Part's), so no manual QA either.
#[must_use]
pub fn nothing_tested(setup: &ResolvedSetup) -> bool {
    !has_checks(setup)
        && setup.dev_server.value.is_none()
        && setup
            .parts
            .value
            .iter()
            .all(|part| part.dev_server.is_none())
}

/// The line of a pass at `sha`: "checks passed at <sha12>".
#[must_use]
pub fn passed_line(sha: &str) -> String {
    format!("{CHECKS_PASSED}{}", sha12(sha))
}

/// The line of the `round`th fail in a row of `what` (a command, or [`UNCOMMITTED`]): "check
/// failed: <what> (round <round>)".
#[must_use]
pub fn failed_line(what: &str, round: usize) -> String {
    format!("{CHECK_FAILED}{what} (round {round})")
}

/// The Item's `next` while its checks run at `sha`: "runs the checks at <sha12>".
#[must_use]
pub fn running(sha: &str) -> String {
    format!("{RUNS_THE_CHECKS}{}", sha12(sha))
}

/// The block after the fix rounds and the escalation: "checks still fail: <what>".
#[must_use]
pub fn still_fail(what: &str) -> String {
    format!("{CHECKS_STILL_FAIL}{what}")
}

/// The block of a run that could not run: "checks did not run: <reason>".
#[must_use]
pub fn did_not_run(reason: &str) -> String {
    format!("{CHECKS_DID_NOT_RUN}{reason}")
}

/// The fix round's text of `command` that failed at `sha` with `code`: "fix: the check
/// \`<command>\` failed at <sha> (exit <code>). Its last lines:" and the last [`TAIL_LINES`]
/// lines of `tail`. A command a signal ended reads "(no exit code)".
#[must_use]
pub fn fix_text(command: &str, sha: &str, code: Option<i32>, tail: &str) -> String {
    let exit = code.map_or_else(|| "no exit code".to_owned(), |code| format!("exit {code}"));
    format!(
        "fix: the check `{command}` failed at {sha} ({exit}). Its last lines:\n{}",
        last_lines(tail, TAIL_LINES)
    )
}

/// The fix round's text of a worktree that is not at the agent's commit `sha`: "fix: commit
/// your work; HEAD is <head>, not <sha>", or, at `sha`, "fix: commit your work; HEAD is
/// <head> with changes not committed"; with `dirty` paths, ": " and the paths after it.
#[must_use]
pub fn commit_text(head: &str, sha: &str, dirty: &[String]) -> String {
    let at = head.starts_with(sha) || sha.starts_with(head);
    let mut text = if at {
        format!("fix: commit your work; HEAD is {head} with changes not committed")
    } else {
        format!("fix: commit your work; HEAD is {head}, not {sha}")
    };
    if !dirty.is_empty() {
        if !at {
            text.push_str(", and has changes not committed");
        }
        text.push_str(": ");
        text.push_str(&dirty.join(", "));
    }
    text
}

/// Whether `a` and `b` name one commit: one is the start of the other (an agent's short SHA
/// and its 12-character form).
#[must_use]
pub fn same_commit(a: &str, b: &str) -> bool {
    !a.is_empty() && !b.is_empty() && (a.starts_with(b) || b.starts_with(a))
}

/// The last `n` lines of `text`, its end's blank lines left out.
pub(crate) fn last_lines(text: &str, n: usize) -> &str {
    let text = text.trim_end();
    let start = text
        .rmatch_indices('\n')
        .nth(n.saturating_sub(1))
        .map_or(0, |(at, _)| at + 1);
    &text[start..]
}

/// How many checks failed in a row in `item`'s current session (Ruling R27): its "check
/// failed:" lines since its last pass, its last `retry` of a checks block ([`CHECKS_AGAIN`]), or
/// the checks' one escalation ([`ESCALATED_FOR_THE_CHECKS`]: the session it starts counts its
/// own rounds). No other start begins a new count: an adoption (a fix round's resumed copy after
/// a restart, R25), a restart command, an over-time restart or a later Run's fresh start.
#[must_use]
pub fn fails_in_a_row(item: &Item) -> usize {
    chain(item)
        .take_while(|line| !line.starts_with(ESCALATED_FOR_THE_CHECKS))
        .filter(|line| line.starts_with(CHECK_FAILED))
        .count()
}

/// Whether `item`'s failing checks escalated already (Ruling R29, spec §10 rule 6: at most one
/// escalation for the same failing checks): an [`ESCALATED_FOR_THE_CHECKS`] line since its last
/// pass or `retry` of a checks block.
#[must_use]
pub fn escalated_for_checks(item: &Item) -> bool {
    chain(item).any(|line| line.starts_with(ESCALATED_FOR_THE_CHECKS))
}

/// `item`'s history lines since its last pass or `retry` of a checks block, newest first.
fn chain(item: &Item) -> impl Iterator<Item = &String> {
    item.history
        .values()
        .rev()
        .take_while(|line| !line.starts_with(CHECKS_PASSED) && line.as_str() != CHECKS_AGAIN)
}

/// The line of the checks' one escalation of `what`: "escalated for the checks: <what>".
#[must_use]
pub fn escalated_line(what: &str) -> String {
    format!("{ESCALATED_FOR_THE_CHECKS}{what}")
}

/// The commit `item`'s checks run at, as its `next` names it ([`running`]); none when they do
/// not run.
#[must_use]
pub fn running_at(item: &Item) -> Option<&str> {
    item.next.as_deref()?.strip_prefix(RUNS_THE_CHECKS)
}

/// Whether `next` is a checks block ([`still_fail`], [`did_not_run`]; a stop at the ceiling's
/// "(stopped at …)" after it too) or the write guard's hold ([`HELD_BY_THE_GUARD`]), which a `retry` runs
/// the checks again on (the hold once the guard is off).
#[must_use]
pub fn is_checks_block(next: &str) -> bool {
    next.starts_with(CHECKS_STILL_FAIL)
        || next.starts_with(CHECKS_DID_NOT_RUN)
        || next == HELD_BY_THE_GUARD
}

/// Whether `item` passed its checks at `sha` before (a `READY:` after the QA of a commit that
/// passed them): nothing runs again.
#[must_use]
pub fn passed_at(item: &Item, sha: &str) -> bool {
    let line = passed_line(sha);
    item.history.values().any(|written| *written == line)
}

/// The commit of `item`'s newest result line its history holds (a `READY:`'s "ready at", a
/// `FIXED:`'s "fixed at", a `QA:`'s "QA: <url> @ <sha>"): what a `retry` checks again.
#[must_use]
pub fn result_sha_of(item: &Item) -> Option<String> {
    item.history
        .values()
        .rev()
        .find_map(|line| result_sha(line))
}

/// Whether `item`'s history holds a result line at `sha` older than its newest one (a `QA:`
/// end at the commit a `READY:` named before).
#[must_use]
pub fn seen_before(item: &Item, sha: &str) -> bool {
    item.history
        .values()
        .filter_map(|line| result_sha(line))
        .filter(|at| same_commit(at, sha))
        .count()
        > 1
}

/// The commit of a result line `line` ("ready at", "fixed at", "QA: <url> @ <sha>"); none for
/// any other line.
fn result_sha(line: &str) -> Option<String> {
    if let Some(sha) = line.strip_prefix("ready at ") {
        return (line == ready_line(sha)).then(|| sha.to_owned());
    }
    if let Some(sha) = line.strip_prefix("fixed at ") {
        return (line == fixed_line(sha)).then(|| sha.to_owned());
    }
    match WorkerResult::parse(line).filter(|_| line.starts_with("QA: ")) {
        Some(WorkerResult::Qa { sha, .. }) => Some(sha),
        _ => None,
    }
}

/// Whether `line` begins an Item's QA: the engine's QA server start ([`qa_server_line`]), or a
/// `qa-serve:` message to its Worker ([`qa_serve_line`], an old store's).
#[must_use]
pub fn is_qa_serve_line(line: &str) -> bool {
    line.starts_with(QA_SERVER_STARTS) || line.starts_with(QA_SERVE_SENT)
}

/// Whether `item` is in its QA (Ruling R28): the engine started its QA server, or a `qa-serve:`
/// message went to its Worker ([`is_qa_serve_line`]), since its newest `READY:` end. Only then
/// is a `QA:` line a QA line; a Worker's `QA:` end that comes without it (an old prompt, an old
/// store) reads as `READY:` at its commit.
#[must_use]
pub fn qa_serving(item: &Item) -> bool {
    item.history
        .values()
        .rev()
        .find(|line| is_qa_serve_line(line) || line.starts_with("ready at "))
        .is_some_and(|line| is_qa_serve_line(line))
}

/// Whether the engine runs `item`'s QA server for its QA now (bounded resources, Task 11): its
/// newest QA start since its newest `READY:` is the engine's ([`qa_server_line`]), not a
/// `qa-serve:` message to its Worker (an old store's).
#[must_use]
pub fn engine_serves_qa(item: &Item) -> bool {
    item.history
        .values()
        .rev()
        .find(|line| is_qa_serve_line(line) || line.starts_with("ready at "))
        .is_some_and(|line| line.starts_with(QA_SERVER_STARTS))
}

/// The commit `item` waits at for its QA server (bounded resources, Task 11): while its `next`
/// is [`super::relay::WAITS_FOR_QA_PLAN`] (the HUD's WORKING · QA PLAN: Jarvis prepares the QA)
/// and its newest QA line since its newest `READY:` is the engine's start
/// ([`qa_server_line`]), with no `QA:` line after it; none at any other time.
#[must_use]
pub fn qa_server_starts_at(item: &Item) -> Option<&str> {
    if item.next.as_deref() != Some(super::relay::WAITS_FOR_QA_PLAN) {
        return None;
    }
    item.history
        .values()
        .rev()
        .find(|line| {
            is_qa_serve_line(line) || line.starts_with("ready at ") || line.starts_with("QA: ")
        })?
        .strip_prefix(QA_SERVER_STARTS)
}

/// The `QA: <url> @ <sha>` line the engine's QA server wrote for `item`'s QA now (bounded
/// resources, Task 11): its newest QA line since its newest `READY:` is a `QA:` line, after the
/// engine's start ([`engine_serves_qa`]); its URL and commit. None at any other time (the start
/// still runs, a session's `qa-serve:`, a newer `READY:`, the card's answer: [`qa_answered`]).
#[must_use]
pub fn engine_qa_line(item: &Item) -> Option<(String, String)> {
    let newest = item.history.values().rev().find(|line| {
        is_qa_serve_line(line)
            || line.starts_with("ready at ")
            || line.starts_with("QA: ")
            || line.starts_with(QA_ANSWERED)
    })?;
    if !newest.starts_with("QA: ") || !engine_serves_qa(item) {
        return None;
    }
    super::qa::qa_line_of(item)
}

/// The line of the QA card's answer at `sha` while the engine runs the QA server: "QA answered
/// at <sha12>".
#[must_use]
pub fn qa_answered_line(sha: &str) -> String {
    format!("{QA_ANSWERED}{}", sha12(sha))
}

/// Whether `item`'s QA card was answered (ruling R19): its newest QA line since its newest
/// `READY:` is the answer's ([`qa_answered_line`]), so the engine's QA server is no longer
/// wanted. A new round's start (its next `READY:`, then [`qa_server_line`]) ends it.
#[must_use]
pub fn qa_answered(item: &Item) -> bool {
    item.history
        .values()
        .rev()
        .find(|line| {
            is_qa_serve_line(line) || line.starts_with("ready at ") || line.starts_with(QA_ANSWERED)
        })
        .is_some_and(|line| line.starts_with(QA_ANSWERED))
}

/// The line of the engine's QA server start at `sha`: "QA server starts at <sha12>".
#[must_use]
pub fn qa_server_line(sha: &str) -> String {
    format!("{QA_SERVER_STARTS}{}", sha12(sha))
}

/// The address of the QA server the engine started on `port`, as the QA card names it.
#[must_use]
pub fn qa_server_url(port: u16) -> String {
    format!("http://localhost:{port}/")
}

/// The reason of the block of an Item whose QA server did not start: "the QA server did not
/// start: <reason>".
#[must_use]
pub fn qa_server_failed(reason: &str) -> String {
    format!("the QA server did not start: {reason}")
}

/// Whether `item`'s history holds a `QA:` line at `sha` (its QA was asked at that commit): a
/// `READY:` at it after `qa: pass` or `qa: none` goes to the publish, not to a second QA.
#[must_use]
pub fn qa_at(item: &Item, sha: &str) -> bool {
    item.history.values().any(|line| {
        line.starts_with("QA: ") && result_sha(line).is_some_and(|at| same_commit(&at, sha))
    })
}

/// The line of a `qa-serve:` message sent at `sha`: "qa-serve sent at <sha12>".
#[must_use]
pub fn qa_serve_line(sha: &str) -> String {
    format!("{QA_SERVE_SENT}{}", sha12(sha))
}

/// The `qa-serve:` message (Ruling R28): after the checks passed at `sha`, the Worker serves
/// that commit on its `port` and ends with its `QA:` line.
#[must_use]
pub fn qa_serve_text(sha: &str, port: u16) -> String {
    format!(
        "qa-serve: the checks passed at {}. Start your dev server on port {port} serving this \
         commit and end with 'QA: <url> @ <sha>'.",
        sha12(sha)
    )
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::domain::repo_setup::{DevServer, Part};

    fn command(text: &str) -> Command {
        Command::parse(text).unwrap()
    }

    fn part(path: &str, checks: &[&str]) -> Part {
        Part {
            path: path.to_owned(),
            checks: checks.iter().map(|text| command(text)).collect(),
            dev_server: None,
        }
    }

    /// A monorepo: an install, the whole repository's lint, and three parts, `packages/ui`
    /// nested in `packages`.
    fn monorepo() -> ResolvedSetup {
        let mut setup = ResolvedSetup::defaults();
        setup.install.value = Some(command("pnpm install"));
        setup.checks.value = vec![command("pnpm lint")];
        setup.parts.value = vec![
            part("apps/web", &["pnpm --filter web test"]),
            part("packages", &["pnpm --filter packages test"]),
            part("packages/ui", &["pnpm --filter ui test", "pnpm lint"]),
        ];
        setup
    }

    fn texts(commands: &[Command]) -> Vec<String> {
        commands.iter().map(ToString::to_string).collect()
    }

    fn paths(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    #[test]
    fn install_then_the_whole_then_the_touched_parts() {
        let commands = commands_for(&monorepo(), &paths(&["apps/web/src/main.ts"]));

        assert_eq!(
            texts(&commands),
            ["pnpm install", "pnpm lint", "pnpm --filter web test"]
        );
    }

    #[test]
    fn a_path_in_no_part_runs_only_the_whole() {
        let commands = commands_for(&monorepo(), &paths(&["README.md", "apps/website/x.ts"]));

        assert_eq!(texts(&commands), ["pnpm install", "pnpm lint"]);
    }

    #[test]
    fn nested_parts_both_run() {
        let commands = commands_for(&monorepo(), &paths(&["packages/ui/button.tsx"]));

        assert_eq!(
            texts(&commands),
            [
                "pnpm install",
                "pnpm lint",
                "pnpm --filter packages test",
                "pnpm --filter ui test"
            ]
        );
    }

    /// `git diff --name-only --no-renames` lists a rename as its old path (deleted) and its
    /// new one (added): both parts run, and a deleted part's path still names its part.
    #[test]
    fn a_rename_counts_both_parts() {
        let commands = commands_for(
            &monorepo(),
            &paths(&["apps/web/old.ts", "packages/ui/new.ts"]),
        );

        assert_eq!(
            texts(&commands),
            [
                "pnpm install",
                "pnpm lint",
                "pnpm --filter web test",
                "pnpm --filter packages test",
                "pnpm --filter ui test"
            ]
        );
    }

    #[test]
    fn each_command_runs_once() {
        let mut setup = monorepo();
        setup
            .parts
            .value
            .push(part("apps/api", &["pnpm --filter web test"]));

        let commands = commands_for(
            &setup,
            &paths(&["apps/web/a.ts", "apps/api/b.ts", "packages/ui/c.ts"]),
        );

        let texts = texts(&commands);
        let mut unique = texts.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(texts.len(), unique.len(), "{texts:?}");
        assert_eq!(texts.len(), 5, "{texts:?}");
    }

    /// A part removed from the setup since the diff: its paths are in no part, the whole runs.
    #[test]
    fn a_deleted_parts_path_runs_only_the_whole() {
        let mut setup = monorepo();
        setup.parts.value.retain(|part| part.path != "apps/web");

        let commands = commands_for(&setup, &paths(&["apps/web/gone.ts"]));

        assert_eq!(texts(&commands), ["pnpm install", "pnpm lint"]);
    }

    #[test]
    fn an_install_with_no_check_runs_nothing() {
        let mut setup = ResolvedSetup::defaults();
        setup.install.value = Some(command("npm ci"));

        assert_eq!(commands_for(&setup, &paths(&["a.ts"])), Vec::new());
        assert!(!has_checks(&setup));
    }

    #[test]
    fn a_part_at_the_root_holds_every_path() {
        assert!(in_part("x.ts", "."));
        assert!(in_part("x/y.ts", ""));
        assert!(in_part("apps/web", "./apps/web/"));
        assert!(!in_part("apps/webx/y.ts", "apps/web"));
    }

    #[test]
    fn every_command_takes_every_part() {
        assert_eq!(every_command(&monorepo()).len(), 5);
    }

    #[test]
    fn nothing_tested_needs_no_check_and_no_dev_server() {
        let mut setup = ResolvedSetup::defaults();
        assert!(nothing_tested(&setup));
        setup.dev_server.value = Some(DevServer {
            command: command("npm run dev"),
            port: 5173,
            worker_ports: 5183,
            start_timeout_secs: crate::domain::repo_setup::START_TIMEOUT_DEFAULT_SECS,
        });
        assert!(!nothing_tested(&setup));
        assert!(!nothing_tested(&monorepo()));
    }

    #[test]
    fn the_fix_text_carries_the_last_120_lines() {
        let tail = (1..=200)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n");

        let text = fix_text("npm test", "3f9a2c1", Some(1), &tail);

        assert!(text.starts_with(
            "fix: the check `npm test` failed at 3f9a2c1 (exit 1). Its last lines:\nline 81\n"
        ));
        assert!(text.ends_with("line 200"), "{text}");
        assert_eq!(text.lines().count(), 121);
    }

    #[test]
    fn a_short_tail_is_carried_whole() {
        assert_eq!(
            fix_text("make", "abc1234", None, "boom\n"),
            "fix: the check `make` failed at abc1234 (no exit code). Its last lines:\nboom"
        );
    }

    #[test]
    fn the_commit_text_names_head_and_sha() {
        assert_eq!(
            commit_text("1111222233334", "3f9a2c1", &[]),
            "fix: commit your work; HEAD is 1111222233334, not 3f9a2c1"
        );
        assert_eq!(
            commit_text("3f9a2c1d4e5f", "3f9a2c1", &["src/a.ts".to_owned()]),
            "fix: commit your work; HEAD is 3f9a2c1d4e5f with changes not committed: src/a.ts"
        );
        assert!(same_commit("3f9a2c1", "3f9a2c1d4e5f"));
        assert!(!same_commit("3f9a2c1", "3f9a2c2"));
    }

    fn item_with(lines: &[&str]) -> Item {
        let mut item = crate::domain::carry::examples::item("acme/demo", 15, "todo");
        for (k, line) in lines.iter().enumerate() {
            item.add_line(
                &crate::domain::Timestamp::from_epoch_millis(1_000 + i64::try_from(k).unwrap()),
                (*line).to_owned(),
            );
        }
        item
    }

    #[test]
    fn fails_count_from_the_last_pass_or_retry() {
        let item = item_with(&[
            "check failed: npm test (round 1)",
            "checks passed at abc",
            "check failed: npm test (round 1)",
            "check failed: npm test (round 2)",
        ]);
        assert_eq!(fails_in_a_row(&item), 2);
        let item = item_with(&["check failed: a (round 1)", CHECKS_AGAIN]);
        assert_eq!(fails_in_a_row(&item), 0);
    }

    #[test]
    fn the_result_sha_is_the_newest_result_line() {
        let item = item_with(&[
            "QA: http://x:1 @ aaa1111",
            "ready at bbb2222",
            "fixed at ccc3333",
        ]);
        assert_eq!(result_sha_of(&item).as_deref(), Some("ccc3333"));
        let item = item_with(&["QA: http://x:1 @ aaa1111", "checks passed at aaa1111"]);
        assert_eq!(result_sha_of(&item).as_deref(), Some("aaa1111"));
    }

    #[test]
    fn a_qa_serve_since_the_last_ready_is_the_qa() {
        let item = item_with(&["ready at aaa1111", "qa-serve sent at aaa1111"]);
        assert!(qa_serving(&item));
        let item = item_with(&[
            "qa-serve sent at aaa1111",
            "QA: http://x:1 @ aaa1111",
            "ready at aaa1111",
        ]);
        assert!(!qa_serving(&item));
        assert!(qa_at(&item, "aaa1111"));
        assert!(!qa_at(&item, "bbb2222"));
        assert!(!qa_serving(&item_with(&["QA: http://x:1 @ aaa1111"])));
    }

    #[test]
    fn the_qa_serve_text_names_the_commit_and_port() {
        assert_eq!(
            qa_serve_text("3f9a2c1d4e5f6a7b", 5174),
            "qa-serve: the checks passed at 3f9a2c1d4e5f. Start your dev server on port 5174 \
             serving this commit and end with 'QA: <url> @ <sha>'."
        );
    }

    /// Ruling R27: the session the checks' one escalation starts counts its own rounds.
    #[test]
    fn the_escalated_session_counts_its_own_fails() {
        let item = item_with(&[
            "check failed: npm test (round 1)",
            "check failed: npm test (round 4)",
            "escalated for the checks: npm test",
            "worker gh-15 started on :5174",
            "check failed: npm test (round 1)",
        ]);
        assert_eq!(fails_in_a_row(&item), 1);
    }

    /// Fix round 2 (A): an adoption (a fix round's resumed copy after a restart, R25) is the
    /// same session.
    #[test]
    fn an_adoption_is_the_same_session() {
        let item = item_with(&[
            "check failed: npm test (round 2)",
            "adopted fake-copy-2",
            "check failed: npm test (round 3)",
        ]);
        assert_eq!(fails_in_a_row(&item), 2);
        assert!(!escalated_for_checks(&item));
    }

    /// Fix round 2 (A): a start the checks did not escalate to (a restart command, an
    /// over-time restart, a later Run's fresh start) is not the checks' one escalation.
    #[test]
    fn a_restart_after_a_fail_is_not_the_escalation() {
        let item = item_with(&["check failed: a (round 1)", "worker gh-15 started"]);
        assert!(!escalated_for_checks(&item));
        assert_eq!(fails_in_a_row(&item), 1);
    }

    /// Ruling R29: the checks' escalation since the last pass or retry is their one.
    #[test]
    fn the_checks_escalate_once_per_chain() {
        let item = item_with(&["check failed: a (round 4)", "escalated for the checks: a"]);
        assert!(escalated_for_checks(&item));
        let item = item_with(&["escalated for the checks: a", CHECKS_AGAIN]);
        assert!(!escalated_for_checks(&item));
        let item = item_with(&["escalated for the checks: a", "checks passed at abc1234"]);
        assert!(!escalated_for_checks(&item));
    }

    /// Fix round 2 (C): a commit's second result line (its `QA:` end after `READY:`) writes no
    /// second "no checks set" line.
    #[test]
    fn a_commit_seen_before_is_known() {
        let item = item_with(&["ready at abc1234", "QA: http://x:1 @ abc1234"]);
        assert!(seen_before(&item, "abc1234"));
        let item = item_with(&["ready at abc1234"]);
        assert!(!seen_before(&item, "abc1234"));
        let item = item_with(&["ready at aaa1111", "ready at abc1234"]);
        assert!(!seen_before(&item, "abc1234"));
    }

    /// The HUD's words of the step (`fixtures/hud-lines.json`) are these.
    #[test]
    fn the_lines_match_the_shared_words() {
        let lines: Value =
            serde_json::from_str(include_str!("../../../fixtures/hud-lines.json")).unwrap();
        assert_eq!(lines["noChecksSet"], json!(NO_CHECKS_SET));
        assert_eq!(lines["checksPassed"], json!(CHECKS_PASSED));
        assert_eq!(lines["checkFailed"], json!(CHECK_FAILED));
        assert_eq!(lines["runsTheChecks"], json!(RUNS_THE_CHECKS));
        assert_eq!(lines["checksStillFail"], json!(CHECKS_STILL_FAIL));
        assert_eq!(lines["checksDidNotRun"], json!(CHECKS_DID_NOT_RUN));
        assert_eq!(lines["nothingTested"], json!(NOTHING_TESTED));
        assert_eq!(lines["qaServeSent"], json!(QA_SERVE_SENT));
        assert_eq!(lines["checksHeld"], json!(HELD_BY_THE_GUARD));
        assert_eq!(
            lines["escalatedForTheChecks"],
            json!(ESCALATED_FOR_THE_CHECKS)
        );
        assert_eq!(lines["qaSkipped"], json!(QA_SKIPPED));
    }
}
