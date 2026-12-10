//! `fake-claude`: the stub `claude` a host's `claude` path points to in the engine's tests
//! and `e2e-app`. It answers the forms the engine runs:
//!
//! - `--version` prints `2.1.318 (Claude Code)`, the version of Plan 2A's real try (the
//!   claims ran on 2.1.317; 2.1.318 changed an ended turn's row words);
//! - `auth status --json` prints a logged-in status and exits 0, or the state its sign-in
//!   left (see [`auth`]);
//! - `auth login --claudeai` acts as the real sign-in did with no terminal and a pipe on stdin
//!   (check C1, 2.1.332): see [`auth`];
//! - `-p …` (a rating) exits 2 unless `--json-schema` holds JSON and the output is
//!   `--output-format stream-json --verbose` (the one form the engine runs, claim 10), reads
//!   the prompt on stdin, finds `<n>` and `<repo>` in its task line, the last line led by
//!   "Rate GitHub issue #" ("Rate GitHub issue #<n> in <repo>.", after the fenced data, the
//!   rules and the skill), and prints the stream: the `system`/`init` line (its `model` the id
//!   `claude-<--model word>-5-5`, as 2.1.318 names the real id there, and no effort), one
//!   `rate_limit_event` line, then the result object as its last line (but under `summaries`);
//! - `-p …` whose prompt's first line is "Write the manual QA plan for GitHub issue #<n> in
//!   <repo>…" is the QA author's call instead (Plan 2B): see [`qa`];
//! - `-p …` whose prompt's first line is "Run the automated QA for GitHub issue #<n> in
//!   <repo>: …" is a QA card's automated QA run (issue #67): see [`qa_run`];
//! - `-p …` whose prompt's first line is "Compare pull request <url> with the design for
//!   issue <url>." is the design check (Plan 3A Task 11), with no `--json-schema`: see
//!   [`design`];
//! - `-p …` whose prompt's last line led by "Review the work plan for GitHub issue #" names
//!   `#<n> in <repo>` is the plan reviewer's call (Task 8): see [`plan_review`];
//! - `-p …` whose prompt's last line led by "Review the change for GitHub issue #" (or "pull
//!   request #", a deep review's) names
//!   `#<n> in <repo>` is the Review step's Claude reviewer (user-flow P2 Task 7): see
//!   [`change_review`];
//! - `-p …` whose prompt's first line is "Check one step for GitHub issue #<n> in <repo>: …"
//!   is an own step's fresh agent (user-flow P4 Task 5), with no `--json-schema`: see
//!   [`fresh`];
//! - `-p …` whose prompt is "Reply with the word OK." is the usage window's probe (Task 6e),
//!   with no `--json-schema`: see [`probe`];
//! - `-p …` whose prompt's first line is "Fill the gaps in the setup of the repository
//!   <repo>: …" is the setup call (user-flow P1 Task 3): see [`setup`];
//! - `-p …` whose prompt's first line is "Draft a GitHub issue for the repository <repo> from
//!   …" is the issue draft's call (user-flow P3 Task 8): see [`draft`].
//! - `-p …` whose prompt's first line is "Read this pull request for a reviewer: <repo>#<n>."
//!   is a review item's quick read (the Review desk, Task 9): see [`quick_read`]. It is
//!   matched before the rating, the fallback of any other prompt.
//!
//! The `rate_limit_event` is claim 10's shape: `rate_limit_info` with `status`,
//! `rateLimitType`, `overageStatus` and `unifiedWindows.{five_hour,seven_day}.{utilization,
//! resetsAt, status}`, by default 0.42 resetting 5 hours from now and 0.17 7 days from now
//! (epoch seconds). A fixture's `windows` replaces `unifiedWindows`; `"windows": null` prints
//! no event. The init line and the event come first in every mode, before a `slow` sleep or
//! an `exit`: a call cut short has the windows on its stdout.
//!
//! A rating reads `$FAKE_CLAUDE_FIXTURES/<owner>-<name>-<n>.json` when it is there:
//! `{"mode": …, "rating": {…fields over the default}}`. The default rating is valid: the
//! signals one file, `named`, `edit`, no risk, tests present (the table's `c2/medium`), plan
//! `none`, a `tldr` naming
//! `<repo>#<n>` that ends with its "Done when" sentence (D21), no questions. The modes:
//!
//! - `ok` (also with no file): the rating;
//! - `bad`: a rating that says a plan is needed with no reason, every time;
//! - `bad-once`: that on the Item's first call only, counted in `$FAKE_CLAUDE_LOG` (without
//!   the log it exits 2);
//! - `no-done-when-once`: on the Item's first call only (counted as `bad-once` counts), the
//!   rating with its `tldr`'s "Done when" sentences dropped; then as `ok`;
//! - `error`: `is_error: true`, no `structured_output`, exit 1;
//! - `not-json`: half an object, exit 0;
//! - `summaries`: the rating as 2.1.319 streams it under `CLAUDE_CODE_ENTRYPOINT=claude-desktop`
//!   (a call started from a desktop session): a `post_turn_summary` line, the result, and after
//!   it the `task_summary` idle clear as the last line, exit 0;
//! - `exit`: the init line and the event, a line on stderr, no result line, exit 1;
//! - `slow`: the init line and the event, sleeps 600 s, then answers as `ok`;
//! - `budget`: the result line of a call `--max-budget-usd` ended (fact 2: `subtype`
//!   `error_max_budget_usd`, `is_error`, no `structured_output`, its cost past the cap), exit 1.
//!   The QA author's and the design check's fixtures take it too.
//!
//! A fixture's `delayMs` makes any mode wait that long before it answers, so a test can see
//! calls overlap.
//!
//! With `$FAKE_CLAUDE_LOG` set, each `-p` call appends one JSON line before it answers:
//! `{argv, cwd, stdin, pid, start, env: {GH_CONFIG_DIR, PATH, ghToken, githubToken,
//! CLAUDE_CODE_DISABLE_ADVISOR_TOOL, effortLevelSet, GIT_CONFIG_COUNT}}` (its argv holds `--model`, `--effort` and
//! `--max-budget-usd`; `effortLevelSet` whether `CLAUDE_CODE_EFFORT_LEVEL` reached the call),
//! `argv[0]` as it was run (the path the helper mapped `claude` to), `start` in milliseconds
//! since the epoch. The fixture is read before the line is written. Once it has answered, the
//! call appends `{pid, end}`, `end` in the same milliseconds (a call killed before it answers
//! writes none): a call's line has `argv`, an end's does not.
//!
//! The Worker forms (`--bg`, `--bg --resume`, `agents`, `stop`, `rm`) are in
//! [`worker_forms`]: they act as `claude` did in Plan 2A's claims (2.1.317) and real try
//! (2.1.318: an ended turn is `blocked`/`idle`), keep their state under `$CLAUDE_CONFIG_DIR`
//! (`testkit::workers`), and need it set (else exit 2). They run on Unix only; on another OS
//! they exit 2 with "not on this OS". Test-only: never bundled.

use std::fs::{self, OpenOptions};
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

/// How long `slow` sleeps: well past any test's rating timeout.
const SLOW: Duration = Duration::from_secs(600);

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version") => {
            println!("2.1.318 (Claude Code)");
            ExitCode::SUCCESS
        }
        Some("auth") if args.get(1).map(String::as_str) == Some("status") => auth::status(),
        Some("auth") if args.get(1).map(String::as_str) == Some("login") => {
            match auth::login(&args) {
                Ok(code) => code,
                Err(message) => {
                    eprintln!("fake-claude: {message}");
                    ExitCode::from(2)
                }
            }
        }
        _ if worker_forms::is_worker_form(&args) => match worker_forms::run(&args) {
            Ok(code) => code,
            Err(message) => {
                eprintln!("fake-claude: {message}");
                ExitCode::from(2)
            }
        },
        Some("-p") => match print_call(&args) {
            Ok(code) => code,
            Err(message) => {
                eprintln!("fake-claude: {message}");
                ExitCode::from(2)
            }
        },
        _ => {
            eprintln!("fake-claude: not a form the engine runs: {args:?}");
            ExitCode::from(2)
        }
    }
}

/// One `-p` call: the QA author's when the prompt's first line says so, else a rating; an
/// error is a usage error, exit 2.
fn print_call(args: &[String]) -> Result<ExitCode, String> {
    let format = args
        .iter()
        .position(|arg| arg == "--output-format")
        .and_then(|at| args.get(at + 1));
    if format.map(String::as_str) != Some("stream-json") {
        return Err(format!(
            "the engine runs --output-format stream-json, not {format:?}"
        ));
    }
    if !args.iter().any(|arg| arg == "--verbose") {
        return Err("--output-format stream-json needs --verbose".to_owned());
    }
    let mut prompt = String::new();
    std::io::stdin()
        .read_to_string(&mut prompt)
        .map_err(|error| format!("stdin: {error}"))?;
    if let Some((n, repo)) = design_issue_of(&prompt) {
        return design::check(args, &prompt, &n, &repo);
    }
    if prompt.trim() == PROBE_PROMPT {
        return probe(args, &prompt);
    }
    if let Some((n, repo)) = fresh_issue_of(&prompt) {
        return fresh::answer(args, &prompt, &n, &repo);
    }
    let schema = args
        .iter()
        .position(|arg| arg == "--json-schema")
        .and_then(|at| args.get(at + 1))
        .ok_or("no --json-schema")?;
    serde_json::from_str::<Value>(schema).map_err(|error| format!("--json-schema: {error}"))?;
    if let Some((n, repo)) = review_issue_of(&prompt) {
        return plan_review::review(args, &prompt, &n, &repo);
    }
    if let Some((n, repo)) = change_review_of(&prompt) {
        return change_review::review(args, &prompt, &n, &repo);
    }
    if let Some(repo) = setup::repo_of(&prompt) {
        return setup::answer(args, &prompt, schema, &repo);
    }
    if let Some(repo) = draft::repo_of(&prompt) {
        return draft::answer(args, &prompt, &repo);
    }
    if let Some((n, repo)) = qa_run_issue_of(&prompt) {
        return qa_run::run(args, &prompt, &n, &repo);
    }
    if let Some((n, repo)) = quick_read::pr_of(&prompt) {
        return quick_read::answer(args, &prompt, &n, &repo);
    }
    match qa_issue_of(&prompt) {
        Some((n, repo)) => qa::author(args, &prompt, &n, &repo),
        None => rate(args, &prompt),
    }
}

/// The usage window probe's prompt (the engine's `routing::PROBE_PROMPT`).
const PROBE_PROMPT: &str = "Reply with the word OK.";

/// The usage window's probe (Task 6e, [C8]): a `-p` with no schema whose prompt is
/// [`PROBE_PROMPT`]. It reads `$FAKE_CLAUDE_FIXTURES/probe.json` when it is there (`mode`,
/// `windows`, as a rating's fixture), logs its call as a rating does, prints the init line and
/// the event, then by `mode`: `ok` (also with no file) the text `OK`, exit 0; `rate-limited`
/// the call at its rate limit ([C8] did not see one: the event's `status` `rejected` on
/// `seven_day`, its utilization 1.0, then an error result), exit 1; `error` no event and an
/// error result, exit 1.
fn probe(args: &[String], prompt: &str) -> Result<ExitCode, String> {
    let fixture = match std::env::var_os("FAKE_CLAUDE_FIXTURES") {
        Some(dir) => match fs::read_to_string(Path::new(&dir).join("probe.json")) {
            Ok(text) => serde_json::from_str::<Map<String, Value>>(&text)
                .map_err(|error| format!("probe.json: {error}"))?,
            Err(_) => Map::new(),
        },
        None => Map::new(),
    };
    let log = std::env::var_os("FAKE_CLAUDE_LOG");
    if let Some(log) = &log {
        append(Path::new(log), &entry(args, prompt))?;
    }
    let mode = fixture.get("mode").and_then(Value::as_str).unwrap_or("ok");
    let answered = match mode {
        "ok" => {
            print_prelude(args, rate_limit_event(&fixture).as_ref());
            print_stream(
                &json!({
                    "type": "result", "subtype": "success", "is_error": false, "result": "OK",
                    "session_id": "fake", "total_cost_usd": 0.0006, "permission_denials": []
                })
                .to_string(),
            );
            ExitCode::SUCCESS
        }
        "rate-limited" => {
            let resets = now_ms() / 1000 + 2 * 86_400;
            let event = json!({
                "type": "rate_limit_event",
                "rate_limit_info": {
                    "status": "rejected", "rateLimitType": "seven_day", "resetsAt": resets,
                    "overageStatus": "rejected",
                    "unifiedWindows": {
                        "seven_day": {"utilization": 1.0, "resetsAt": resets, "status": "rejected"}
                    }
                },
                "uuid": "fake-event", "session_id": "fake"
            });
            print_prelude(args, Some(&event));
            print_stream(
                &json!({
                    "type": "result", "subtype": "error_during_execution", "is_error": true,
                    "result": "the usage limit is reached", "session_id": "fake",
                    "total_cost_usd": 0.0, "permission_denials": []
                })
                .to_string(),
            );
            ExitCode::FAILURE
        }
        "error" => {
            print_prelude(args, None);
            print_stream(
                &json!({
                    "type": "result", "subtype": "error_during_execution", "is_error": true,
                    "result": "the fake probe failed", "session_id": "fake",
                    "total_cost_usd": 0.0, "permission_denials": []
                })
                .to_string(),
            );
            ExitCode::FAILURE
        }
        other => return Err(format!("unknown probe mode {other:?}")),
    };
    if let Some(log) = &log {
        append(
            Path::new(log),
            &json!({"pid": std::process::id(), "end": now_ms()}),
        )?;
    }
    Ok(answered)
}

/// One rating call.
fn rate(args: &[String], prompt: &str) -> Result<ExitCode, String> {
    let (n, repo) = issue_of(prompt).ok_or("the prompt has no task line naming an issue")?;
    // The fixture is read before the call is logged: a test that changes it once it sees
    // the log line changes the next call, never this one.
    let fixture = fixture(&repo, &n)?;
    let log = std::env::var_os("FAKE_CLAUDE_LOG");
    let earlier = match &log {
        Some(log) => calls_for(Path::new(log), &n, &repo),
        None => 0,
    };
    if let Some(log) = &log {
        append(Path::new(log), &entry(args, prompt))?;
    }
    let mode = match fixture.get("mode").and_then(Value::as_str).unwrap_or("ok") {
        once @ ("bad-once" | "no-done-when-once") if log.is_none() => {
            return Err(format!("{once} needs $FAKE_CLAUDE_LOG"));
        }
        "bad-once" if earlier == 0 => "bad",
        "no-done-when-once" if earlier == 0 => "no-done-when",
        "bad-once" | "no-done-when-once" => "ok",
        mode => mode,
    };
    let mut rating = default_rating(&n, &repo);
    if let Some(Value::Object(fields)) = fixture.get("rating") {
        rating.extend(fields.clone());
    }
    if let Some(delay) = fixture.get("delayMs").and_then(Value::as_u64) {
        std::thread::sleep(Duration::from_millis(delay));
    }
    print_prelude(args, rate_limit_event(&fixture).as_ref());
    let answered = answer(mode, &rating);
    if let Some(log) = &log {
        append(
            Path::new(log),
            &json!({"pid": std::process::id(), "end": now_ms()}),
        )?;
    }
    answered
}

/// Milliseconds since the epoch, for the log's `start` and `end`.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// The `rate_limit_event` line a call of `fixture` prints before its result: claim 10's
/// shape with the default windows (resetting 5 hours and 7 days from now, so they are never
/// past), the fixture's `windows` in their place, or none for `"windows": null`.
fn rate_limit_event(fixture: &Map<String, Value>) -> Option<Value> {
    let now_s = now_ms() / 1000;
    let windows = match fixture.get("windows") {
        Some(Value::Null) => return None,
        Some(windows) => windows.clone(),
        None => json!({
            "five_hour": {"utilization": 0.42, "resetsAt": now_s + 5 * 3600, "status": "allowed"},
            "seven_day": {"utilization": 0.17, "resetsAt": now_s + 7 * 86_400, "status": "allowed"}
        }),
    };
    Some(json!({
        "type": "rate_limit_event",
        "rate_limit_info": {
            "status": "allowed", "rateLimitType": "five_hour", "overageStatus": "rejected",
            "unifiedWindows": windows
        },
        "uuid": "fake-event", "session_id": "fake"
    }))
}

/// Prints the head of one `-p` call's stream, flushed at once: the `system`/`init` line (its
/// `model` the id of the call's `--model` word, `claude-<word>-5-5`; no effort, as 2.1.318
/// writes none), then `event` when there is one.
fn print_prelude(args: &[String], event: Option<&Value>) {
    let mut init = json!({
        "type": "system", "subtype": "init", "session_id": "fake",
        "tools": ["Read", "Grep", "Glob"], "permissionMode": "default"
    });
    if let Some(word) = args
        .iter()
        .position(|arg| arg == "--model")
        .and_then(|at| args.get(at + 1))
    {
        init["model"] = json!(format!("claude-{word}-5-5"));
    }
    println!("{init}");
    if let Some(event) = event {
        println!("{event}");
    }
    let _ = std::io::stdout().flush();
}

/// Prints the result line of one `-p` call's stream: `result` (a value, or a line that is no
/// JSON).
fn print_stream(result: &str) {
    println!("{result}");
}

/// Prints what `mode` answers with `rating`; its exit code.
fn answer(mode: &str, rating: &Map<String, Value>) -> Result<ExitCode, String> {
    let rating = rating.clone();
    match mode {
        "ok" => Ok(print_rating(&rating)),
        "summaries" => {
            println!(
                "{}",
                json!({
                    "type": "system", "subtype": "post_turn_summary",
                    "summarizes_uuid": "fake-turn", "status_category": "completed",
                    "status_detail": "rated", "needs_action": "",
                    "uuid": "fake-summary", "session_id": "fake"
                })
            );
            let ended = print_rating(&rating);
            println!(
                "{}",
                json!({
                    "type": "system", "subtype": "task_summary", "detail": null,
                    "uuid": "fake-clear", "session_id": "fake"
                })
            );
            Ok(ended)
        }
        "slow" => {
            std::thread::sleep(SLOW);
            Ok(print_rating(&rating))
        }
        "bad" => Ok(print_rating(&broken(rating))),
        "no-done-when" => Ok(print_rating(&without_done_when(rating))),
        "error" => {
            let failed = json!({
                "type": "result", "subtype": "error_during_execution", "is_error": true,
                "result": "the fake rater failed", "session_id": "fake",
                "total_cost_usd": 0.0, "permission_denials": []
            });
            print_stream(&failed.to_string());
            Ok(ExitCode::FAILURE)
        }
        "not-json" => {
            print_stream(r#"{"type":"result","is_error":false,"structured_out"#);
            Ok(ExitCode::SUCCESS)
        }
        "exit" => {
            eprintln!("fake-claude: the call failed");
            Ok(ExitCode::FAILURE)
        }
        "budget" => Ok(print_budget_stop()),
        other => Err(format!("unknown mode {other:?}")),
    }
}

/// Prints the result line of a call its `--max-budget-usd` ended (fact 2), exit 1.
fn print_budget_stop() -> ExitCode {
    let stopped = json!({
        "type": "result", "subtype": "error_max_budget_usd", "is_error": true,
        "session_id": "fake", "total_cost_usd": 1.04, "permission_denials": []
    });
    print_stream(&stopped.to_string());
    ExitCode::FAILURE
}

/// `<n>` and `<repo>` of the rating's task line, "Rate GitHub issue #<n> in <repo>.": the
/// prompt's last line led by it (the data comes first, fenced, and the task last).
fn issue_of(prompt: &str) -> Option<(String, String)> {
    let line = prompt
        .lines()
        .rfind(|line| line.starts_with("Rate GitHub issue #"))?;
    issue_after(line, "Rate GitHub issue #")
}

/// `<n>` and `<repo>` of the plan reviewer's task line, "Review the work plan for GitHub issue
/// #<n> in <repo>.": the prompt's last line led by it (the data comes first, fenced).
fn review_issue_of(prompt: &str) -> Option<(String, String)> {
    const LEAD: &str = "Review the work plan for GitHub issue #";
    let line = prompt.lines().rfind(|line| line.starts_with(LEAD))?;
    issue_after(line, LEAD)
}

/// `<n>` and `<repo>` of the Review step's reviewer prompt's last task line, "Review the change
/// for GitHub issue #<n> in <repo>.".
fn change_review_of(prompt: &str) -> Option<(String, String)> {
    const LEADS: [&str; 2] = [
        "Review the change for GitHub issue #",
        "Review the change for pull request #",
    ];
    LEADS.iter().find_map(|lead| {
        let line = prompt.lines().rfind(|line| line.starts_with(lead))?;
        issue_after(line, lead)
    })
}

/// `<n>` and `<repo>` of the QA author's first line, "Write the manual QA plan for GitHub
/// issue #<n> in <repo>: …".
fn qa_issue_of(prompt: &str) -> Option<(String, String)> {
    issue_after(prompt, "Write the manual QA plan for GitHub issue #")
}

/// `<n>` and `<repo>` of the automated QA run's first line, "Run the automated QA for GitHub
/// issue #<n> in <repo>: …".
fn qa_run_issue_of(prompt: &str) -> Option<(String, String)> {
    issue_after(prompt, "Run the automated QA for GitHub issue #")
}

/// `<n>` and `<repo>` of the design check's first line, "Compare pull request <url> with the
/// design for issue `https://github.com/<repo>/issues/<n>`.".
fn design_issue_of(prompt: &str) -> Option<(String, String)> {
    let rest = prompt
        .lines()
        .next()?
        .strip_prefix("Compare pull request ")?;
    let (_, issue) = rest.split_once(" with the design for issue ")?;
    let path = issue
        .split_whitespace()
        .next()?
        .trim_end_matches('.')
        .strip_prefix("https://github.com/")?;
    let (repo, n) = path.split_once("/issues/")?;
    Some((n.to_owned(), repo.to_owned()))
}

/// `<n>` and `<repo>` of an own step's fresh agent's first line, "Check one step for GitHub
/// issue #<n> in <repo>: <name>." (user-flow P4 Task 5).
fn fresh_issue_of(prompt: &str) -> Option<(String, String)> {
    issue_after(prompt, "Check one step for GitHub issue #")
}

/// `<n>` and `<repo>` of a first line led by `lead`, then `<n> in <repo>` (the repository's
/// trailing `:`, `.` or `,` dropped).
fn issue_after(prompt: &str, lead: &str) -> Option<(String, String)> {
    let rest = prompt.lines().next()?.strip_prefix(lead)?;
    let (n, rest) = rest.split_once(" in ")?;
    let repo = rest
        .split_whitespace()
        .next()?
        .trim_end_matches([':', '.', ',']);
    Some((n.to_owned(), repo.to_owned()))
}

/// The rating fixture of the Item, or an empty object when there is none.
fn fixture(repo: &str, n: &str) -> Result<Map<String, Value>, String> {
    fixture_in("", repo, n)
}

/// The fixture of the Item in `folder` of `$FAKE_CLAUDE_FIXTURES` (`""` its top), or an
/// empty object when there is none.
fn fixture_in(folder: &str, repo: &str, n: &str) -> Result<Map<String, Value>, String> {
    let Some(dir) = std::env::var_os("FAKE_CLAUDE_FIXTURES") else {
        return Ok(Map::new());
    };
    let path = Path::new(&dir)
        .join(folder)
        .join(format!("{}-{n}.json", repo.replace('/', "-")));
    match fs::read_to_string(&path) {
        Ok(text) => {
            serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// The valid rating of `<repo>#<n>` for the prompt's Setup.
fn default_rating(n: &str, repo: &str) -> Map<String, Value> {
    let n_value = n
        .parse::<u64>()
        .map_or_else(|_| json!(n), |number| json!(number));
    let rating = json!({
        "n": n_value,
        "issueType": "Issue",
        "signals": {"size": "one", "clarity": "named", "novelty": "edit", "risk": "none",
            "tests": "present"},
        "tierReason": "the fake rater counts one file",
        "plan": "none",
        "planReason": "",
        "design": "none",
        "designRef": "",
        "tldr": format!("The fake rater rated {repo}#{n}. Done when the fake's check passes."),
        "links": [],
        "questions": [],
        "dependsOn": []
    });
    match rating {
        Value::Object(fields) => fields,
        _ => Map::new(),
    }
}

/// `rating` that says a plan is needed with no reason: schema-valid, against a rater rule.
fn broken(mut rating: Map<String, Value>) -> Map<String, Value> {
    rating.insert("plan".to_owned(), json!("needed"));
    rating.insert("planReason".to_owned(), json!(""));
    rating
}

/// `rating` with every sentence of its `tldr` that starts with "Done when" dropped:
/// schema-valid, against D21's rule.
fn without_done_when(mut rating: Map<String, Value>) -> Map<String, Value> {
    let tldr = rating
        .get("tldr")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let kept: Vec<&str> = tldr
        .split_inclusive('.')
        .filter(|sentence| {
            !sentence
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("done when")
        })
        .collect();
    let kept = kept.concat().trim().to_owned();
    rating.insert("tldr".to_owned(), json!(kept));
    rating
}

fn print_rating(rating: &Map<String, Value>) -> ExitCode {
    let result = json!({
        "type": "result", "subtype": "success", "is_error": false,
        "result": "rated", "session_id": "fake",
        "total_cost_usd": 0.01,
        "usage": {"input_tokens": 10, "output_tokens": 5},
        "permission_denials": [],
        "structured_output": rating
    });
    print_stream(&result.to_string());
    ExitCode::SUCCESS
}

/// The log line of this call.
fn entry(args: &[String], prompt: &str) -> Value {
    let var = |name: &str| std::env::var(name).ok();
    // Its real `argv[0]`: the path the helper mapped `claude` to.
    let logged_argv: Vec<String> = std::env::args()
        .take(1)
        .chain(args.iter().cloned())
        .collect();
    json!({
        "argv": logged_argv,
        "cwd": std::env::current_dir().ok(),
        "stdin": prompt,
        "pid": std::process::id(),
        "start": now_ms(),
        "env": {
            "GH_CONFIG_DIR": var("GH_CONFIG_DIR"),
            "PATH": var("PATH"),
            "ghToken": var("GH_TOKEN").is_some(),
            "githubToken": var("GITHUB_TOKEN").is_some(),
            "CLAUDE_CODE_DISABLE_ADVISOR_TOOL": var("CLAUDE_CODE_DISABLE_ADVISOR_TOOL"),
            "effortLevelSet": std::env::var_os("CLAUDE_CODE_EFFORT_LEVEL").is_some(),
            "GIT_CONFIG_COUNT": var("GIT_CONFIG_COUNT"),
        }
    })
}

/// Appends `entry` as one line, in one write.
fn append(log: &Path, entry: &Value) -> Result<(), String> {
    let mut line = entry.to_string();
    line.push('\n');
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .and_then(|mut file| file.write_all(line.as_bytes()))
        .map_err(|error| format!("{}: {error}", log.display()))
}

/// How many rating calls the log holds for `<repo>#<n>`.
fn calls_for(log: &Path, n: &str, repo: &str) -> usize {
    logged_calls(log, n, repo, issue_of)
}

/// How many calls the log holds whose stdin `of` reads as `<repo>#<n>`: a rating's and a
/// QA author's are counted apart.
fn logged_calls(
    log: &Path,
    n: &str,
    repo: &str,
    of: fn(&str) -> Option<(String, String)>,
) -> usize {
    let text = fs::read_to_string(log).unwrap_or_default();
    text.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|entry| {
            entry["stdin"]
                .as_str()
                .and_then(of)
                .is_some_and(|(logged_n, logged_repo)| logged_n == n && logged_repo == repo)
        })
        .count()
}

/// The QA author's `-p` form (Plan 2B): a prompt whose first line is "Write the manual QA
/// plan for GitHub issue #<n> in <repo>…" answers from
/// `$FAKE_CLAUDE_FIXTURES/qa/<owner>-<name>-<n>.json` when it is there: `{mode?, plan?: {…
/// fields over the default}, none?: "<sentence>", delayMs?}`. The default plan: `question`
/// "Test <repo>#<n>: 2 tests", an `evidence` line, `login` null and two tests `QA1` and
/// `QA2`, each with every field (`id`, `criterion`, `role`, `title`, `steps`, `expected`,
/// `result` null). After an earlier round (issue #95: the prompt's earlier round names each
/// test's verdict) it answers as an author keeps and asks: each test the earlier round passed
/// is kept (`result` `pass`), every other test gets a `why`. The modes:
///
/// - `ok` (also with no file): the plan;
/// - `none`: `{"none": <the fixture's sentence, else a default one>}`;
/// - `bad-once`: nine tests on the Item's first QA call only (counted in `$FAKE_CLAUDE_LOG`
///   apart from its rating calls; without the log it exits 2); then as `ok`;
/// - `error`: `is_error: true`, no `structured_output`, exit 1;
/// - `budget`: a rating's `budget` stop.
///
/// The answer is the stream a rating prints (the init line and the `rate_limit_event`, then the result object
/// with `structured_output` and `total_cost_usd` 0.01), and the call is logged as a rating is.
mod qa {
    use std::path::Path;
    use std::process::ExitCode;
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::{
        append, entry, fixture_in, logged_calls, now_ms, print_budget_stop, print_prelude,
        print_stream, qa_issue_of, rate_limit_event,
    };

    /// How many tests `bad-once` answers: one more than the author may write.
    const TOO_MANY: usize = 9;

    /// One QA author call for `<repo>#<n>`.
    pub fn author(args: &[String], prompt: &str, n: &str, repo: &str) -> Result<ExitCode, String> {
        let fixture = fixture_in("qa", repo, n)?;
        let log = std::env::var_os("FAKE_CLAUDE_LOG");
        let earlier = match &log {
            Some(log) => logged_calls(Path::new(log), n, repo, qa_issue_of),
            None => 0,
        };
        if let Some(log) = &log {
            append(Path::new(log), &entry(args, prompt))?;
        }
        let mode = match fixture.get("mode").and_then(Value::as_str).unwrap_or("ok") {
            "bad-once" if log.is_none() => return Err("bad-once needs $FAKE_CLAUDE_LOG".into()),
            "bad-once" if earlier == 0 => "bad",
            "bad-once" => "ok",
            mode => mode,
        };
        let mut plan = default_plan(n, repo);
        if let (Value::Object(plan), Some(Value::Object(fields))) = (&mut plan, fixture.get("plan"))
        {
            plan.extend(fields.clone());
        }
        if let Some(delay) = fixture.get("delayMs").and_then(Value::as_u64) {
            std::thread::sleep(Duration::from_millis(delay));
        }
        print_prelude(args, rate_limit_event(&fixture).as_ref());
        keep_and_ask(&mut plan, prompt);
        let answered = match mode {
            "ok" => Ok(print_plan(&plan)),
            "bad" => {
                plan["tests"] = (1..=TOO_MANY).map(test).collect();
                Ok(print_plan(&plan))
            }
            "none" => {
                let why = fixture
                    .get("none")
                    .and_then(Value::as_str)
                    .unwrap_or("The change has nothing a person can see, run or check.");
                Ok(print_plan(&json!({"none": why})))
            }
            "error" => {
                let failed = json!({
                    "type": "result", "subtype": "error_during_execution", "is_error": true,
                    "result": "the fake QA author failed", "session_id": "fake",
                    "total_cost_usd": 0.0, "permission_denials": []
                });
                print_stream(&failed.to_string());
                Ok(ExitCode::FAILURE)
            }
            "budget" => Ok(print_budget_stop()),
            other => Err(format!(
                "qa/{}-{n}.json: unknown mode {other:?}",
                repo.replace('/', "-")
            )),
        };
        if let Some(log) = &log {
            append(
                Path::new(log),
                &json!({"pid": std::process::id(), "end": now_ms()}),
            )?;
        }
        answered
    }

    /// Issue #95: after an earlier round (a JSON line of the prompt's earlier round names a test's
    /// `verdict`), each test of `plan` that round passed is kept with `result` `pass`, and every
    /// other test without a `why` gets one. Round 1 changes nothing.
    fn keep_and_ask(plan: &mut Value, prompt: &str) {
        let earlier: Vec<Value> = prompt
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|line| line.get("verdict").is_some())
            .collect();
        if earlier.is_empty() {
            return;
        }
        let passed = |id: &Value| {
            earlier
                .iter()
                .any(|line| line["id"] == *id && line["verdict"] == "pass")
        };
        let Some(tests) = plan.get_mut("tests").and_then(Value::as_array_mut) else {
            return;
        };
        for test in tests {
            if passed(&test["id"]) {
                test["result"] = json!("pass");
                test["why"] = Value::Null;
            } else if test.get("why").is_none_or(Value::is_null) {
                test["why"] = json!("The change since the earlier round can change it.");
            }
        }
    }

    /// The valid plan of `<repo>#<n>`: two tests.
    fn default_plan(n: &str, repo: &str) -> Value {
        json!({
            "question": format!("Test {repo}#{n}: 2 tests"),
            "evidence": format!("The fake QA author read the diff of {repo}#{n}."),
            "login": null,
            "tests": [test(1), test(2)],
        })
    }

    /// Test `QA<k>`, every field filled.
    fn test(k: usize) -> Value {
        json!({
            "id": format!("QA{k}"),
            "criterion": format!("The issue's criterion {k} holds"),
            "role": "developer",
            "title": format!("Criterion {k} by hand"),
            "data": "none",
            "steps": [format!("Open the page criterion {k} names"), "Do what it asks"],
            "expected": format!("Criterion {k} holds"),
            "result": null,
        })
    }

    fn print_plan(output: &Value) -> ExitCode {
        let result = json!({
            "type": "result", "subtype": "success", "is_error": false,
            "result": "planned", "session_id": "fake",
            "total_cost_usd": 0.01,
            "usage": {"input_tokens": 10, "output_tokens": 5},
            "permission_denials": [],
            "structured_output": output
        });
        print_stream(&result.to_string());
        ExitCode::SUCCESS
    }
}

/// The design check's `-p` form (Plan 3A Task 11): a prompt whose first line is "Compare pull
/// request <url> with the design for issue `https://github.com/<repo>/issues/<n>`." answers
/// from `$FAKE_CLAUDE_FIXTURES/design/<owner>-<name>-<n>.json` when it is there: `{mode?,
/// answers?: ["<text>", …], delayMs?}`. The Item's k-th design call (counted in
/// `$FAKE_CLAUDE_LOG`, without it the first) answers `answers[k]`, the last one again past
/// the list's end; no file or no `answers` answers `PASS`. The modes:
///
/// - `ok` (also with no file): that text as the result;
/// - `error`: `is_error: true`, exit 1;
/// - `budget`: a rating's `budget` stop.
///
/// The answer is the stream a rating prints, its result object's `result` the text (no
/// `structured_output`), and the call is logged as a rating is.
mod design {
    use std::path::Path;
    use std::process::ExitCode;
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::{
        append, design_issue_of, entry, fixture_in, logged_calls, now_ms, print_budget_stop,
        print_prelude, print_stream, rate_limit_event,
    };

    /// One design check of `<repo>#<n>`'s PR.
    pub fn check(args: &[String], prompt: &str, n: &str, repo: &str) -> Result<ExitCode, String> {
        let fixture = fixture_in("design", repo, n)?;
        let log = std::env::var_os("FAKE_CLAUDE_LOG");
        let earlier = match &log {
            Some(log) => logged_calls(Path::new(log), n, repo, design_issue_of),
            None => 0,
        };
        if let Some(log) = &log {
            append(Path::new(log), &entry(args, prompt))?;
        }
        let text = fixture
            .get("answers")
            .and_then(Value::as_array)
            .and_then(|answers| answers.get(earlier).or_else(|| answers.last()))
            .and_then(Value::as_str)
            .unwrap_or("PASS")
            .to_owned();
        if let Some(delay) = fixture.get("delayMs").and_then(Value::as_u64) {
            std::thread::sleep(Duration::from_millis(delay));
        }
        print_prelude(args, rate_limit_event(&fixture).as_ref());
        let answered = match fixture.get("mode").and_then(Value::as_str).unwrap_or("ok") {
            "ok" => {
                let result = json!({
                    "type": "result", "subtype": "success", "is_error": false,
                    "result": text, "session_id": "fake",
                    "total_cost_usd": 0.02,
                    "usage": {"input_tokens": 20, "output_tokens": 5},
                    "permission_denials": []
                });
                print_stream(&result.to_string());
                Ok(ExitCode::SUCCESS)
            }
            "error" => {
                let failed = json!({
                    "type": "result", "subtype": "error_during_execution", "is_error": true,
                    "result": "the fake design check failed", "session_id": "fake",
                    "total_cost_usd": 0.0, "permission_denials": []
                });
                print_stream(&failed.to_string());
                Ok(ExitCode::FAILURE)
            }
            "budget" => Ok(print_budget_stop()),
            other => Err(format!(
                "design/{}-{n}.json: unknown mode {other:?}",
                repo.replace('/', "-")
            )),
        };
        if let Some(log) = &log {
            append(
                Path::new(log),
                &json!({"pid": std::process::id(), "end": now_ms()}),
            )?;
        }
        answered
    }
}

/// An own step's fresh agent's `-p` form (user-flow P4 Task 5): a prompt whose first line is
/// "Check one step for GitHub issue #<n> in <repo>: <name>.", with no `--json-schema`. It
/// answers from `$FAKE_CLAUDE_FIXTURES/fresh/<owner>-<name>-<n>.json` when it is there:
/// `{mode?, answers?: [<text>, …], delayMs?}`; the Item's k-th call (counted in
/// `$FAKE_CLAUDE_LOG`) answers `answers[k]`, the last one again past the list's end; no file or
/// no `answers` answers `PASS`. The modes: `ok` (also with no file) that text as the result;
/// `error` an error result, exit 1.
mod fresh {
    use std::path::Path;
    use std::process::ExitCode;
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::{
        append, entry, fixture_in, fresh_issue_of, logged_calls, now_ms, print_prelude,
        print_stream, rate_limit_event,
    };

    /// One fresh agent's call of `<repo>#<n>`'s own step.
    pub fn answer(args: &[String], prompt: &str, n: &str, repo: &str) -> Result<ExitCode, String> {
        let fixture = fixture_in("fresh", repo, n)?;
        let log = std::env::var_os("FAKE_CLAUDE_LOG");
        let earlier = match &log {
            Some(log) => logged_calls(Path::new(log), n, repo, fresh_issue_of),
            None => 0,
        };
        if let Some(log) = &log {
            append(Path::new(log), &entry(args, prompt))?;
        }
        let text = fixture
            .get("answers")
            .and_then(Value::as_array)
            .and_then(|answers| answers.get(earlier).or_else(|| answers.last()))
            .and_then(Value::as_str)
            .unwrap_or("PASS")
            .to_owned();
        if let Some(delay) = fixture.get("delayMs").and_then(Value::as_u64) {
            std::thread::sleep(Duration::from_millis(delay));
        }
        print_prelude(args, rate_limit_event(&fixture).as_ref());
        let answered = match fixture.get("mode").and_then(Value::as_str).unwrap_or("ok") {
            "ok" => {
                let result = json!({
                    "type": "result", "subtype": "success", "is_error": false,
                    "result": text, "session_id": "fake",
                    "total_cost_usd": 0.01,
                    "usage": {"input_tokens": 20, "output_tokens": 5},
                    "permission_denials": []
                });
                print_stream(&result.to_string());
                Ok(ExitCode::SUCCESS)
            }
            "error" => {
                let failed = json!({
                    "type": "result", "subtype": "error_during_execution", "is_error": true,
                    "result": "the fake fresh agent failed", "session_id": "fake",
                    "total_cost_usd": 0.0, "permission_denials": []
                });
                print_stream(&failed.to_string());
                Ok(ExitCode::FAILURE)
            }
            other => Err(format!(
                "fresh/{}-{n}.json: unknown mode {other:?}",
                repo.replace('/', "-")
            )),
        };
        if let Some(log) = &log {
            append(
                Path::new(log),
                &json!({"pid": std::process::id(), "end": now_ms()}),
            )?;
        }
        answered
    }
}

/// The plan reviewer's `-p` form (Task 8): a prompt whose last task line reads "Review the work
/// plan for GitHub issue #<n> in <repo>." answers from
/// `$FAKE_CLAUDE_FIXTURES/plan-review/<owner>-<name>-<n>.json` when it is there: `{mode?,
/// answers?: [<verdict object>, …], delayMs?}`. The Item's k-th reviewer call (counted in
/// `$FAKE_CLAUDE_LOG`, without it the first) answers `answers[k]`, the last one again past the
/// list's end; no file or no `answers` approves (`{"verdict": "approve", "findings": [],
/// "question": ""}`). The modes:
///
/// - `ok` (also with no file): that verdict as `structured_output`;
/// - `error`: `is_error: true`, no `structured_output`, exit 1;
/// - `budget`: a rating's `budget` stop (`error_max_budget_usd`).
///
/// The answer is the stream a rating prints, and the call is logged as a rating is.
mod plan_review {
    use std::path::Path;
    use std::process::ExitCode;
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::{
        append, entry, fixture_in, logged_calls, now_ms, print_budget_stop, print_prelude,
        print_stream, rate_limit_event, review_issue_of,
    };

    /// One reviewer call for `<repo>#<n>`'s plan.
    pub fn review(args: &[String], prompt: &str, n: &str, repo: &str) -> Result<ExitCode, String> {
        let fixture = fixture_in("plan-review", repo, n)?;
        let log = std::env::var_os("FAKE_CLAUDE_LOG");
        let earlier = match &log {
            Some(log) => logged_calls(Path::new(log), n, repo, review_issue_of),
            None => 0,
        };
        if let Some(log) = &log {
            append(Path::new(log), &entry(args, prompt))?;
        }
        let verdict = fixture
            .get("answers")
            .and_then(Value::as_array)
            .and_then(|answers| answers.get(earlier).or_else(|| answers.last()))
            .cloned()
            .unwrap_or_else(|| json!({"verdict": "approve", "findings": [], "question": ""}));
        if let Some(delay) = fixture.get("delayMs").and_then(Value::as_u64) {
            std::thread::sleep(Duration::from_millis(delay));
        }
        print_prelude(args, rate_limit_event(&fixture).as_ref());
        let answered = match fixture.get("mode").and_then(Value::as_str).unwrap_or("ok") {
            "ok" => {
                let result = json!({
                    "type": "result", "subtype": "success", "is_error": false,
                    "result": "reviewed", "session_id": "fake",
                    "total_cost_usd": 0.05,
                    "usage": {"input_tokens": 30, "output_tokens": 8},
                    "permission_denials": [],
                    "structured_output": verdict
                });
                print_stream(&result.to_string());
                Ok(ExitCode::SUCCESS)
            }
            "error" => {
                let failed = json!({
                    "type": "result", "subtype": "error_during_execution", "is_error": true,
                    "result": "the fake plan reviewer failed", "session_id": "fake",
                    "total_cost_usd": 0.0, "permission_denials": []
                });
                print_stream(&failed.to_string());
                Ok(ExitCode::FAILURE)
            }
            "budget" => Ok(print_budget_stop()),
            other => Err(format!(
                "plan-review/{}-{n}.json: unknown mode {other:?}",
                repo.replace('/', "-")
            )),
        };
        if let Some(log) = &log {
            append(
                Path::new(log),
                &json!({"pid": std::process::id(), "end": now_ms()}),
            )?;
        }
        answered
    }
}

/// The Review step's Claude reviewer (user-flow P2 Task 7): a prompt whose last task line reads
/// "Review the change for GitHub issue #<n> in <repo>." answers from
/// `$FAKE_CLAUDE_FIXTURES/review/<owner>-<name>-<n>.json` when it is there: `{mode?, answers?:
/// [<findings object>, …], delayMs?}`. The Item's k-th reviewer call (counted in
/// `$FAKE_CLAUDE_LOG`, without it the first) answers `answers[k]`, the last one again past the
/// list's end; no file or no `answers` finds nothing (`{"findings": []}`). The modes: `ok` (also
/// with no file) that object as `structured_output`; `error` an error result, exit 1; `budget`
/// a rating's `budget` stop. The call is logged as a rating is.
mod change_review {
    use std::path::Path;
    use std::process::ExitCode;
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::{
        append, change_review_of, entry, fixture_in, logged_calls, now_ms, print_budget_stop,
        print_prelude, print_stream, rate_limit_event,
    };

    /// One reviewer call for `<repo>#<n>`'s change.
    pub fn review(args: &[String], prompt: &str, n: &str, repo: &str) -> Result<ExitCode, String> {
        let fixture = fixture_in("review", repo, n)?;
        let log = std::env::var_os("FAKE_CLAUDE_LOG");
        let earlier = match &log {
            Some(log) => logged_calls(Path::new(log), n, repo, change_review_of),
            None => 0,
        };
        if let Some(log) = &log {
            append(Path::new(log), &entry(args, prompt))?;
        }
        let answer = fixture
            .get("answers")
            .and_then(Value::as_array)
            .and_then(|answers| answers.get(earlier).or_else(|| answers.last()))
            .cloned()
            .unwrap_or_else(|| json!({"findings": []}));
        if let Some(delay) = fixture.get("delayMs").and_then(Value::as_u64) {
            std::thread::sleep(Duration::from_millis(delay));
        }
        print_prelude(args, rate_limit_event(&fixture).as_ref());
        let answered = match fixture.get("mode").and_then(Value::as_str).unwrap_or("ok") {
            "ok" => {
                let result = json!({
                    "type": "result", "subtype": "success", "is_error": false,
                    "result": "reviewed", "session_id": "fake",
                    "total_cost_usd": 0.05,
                    "usage": {"input_tokens": 30, "output_tokens": 8},
                    "permission_denials": [],
                    "structured_output": answer
                });
                print_stream(&result.to_string());
                Ok(ExitCode::SUCCESS)
            }
            "error" => {
                let failed = json!({
                    "type": "result", "subtype": "error_during_execution", "is_error": true,
                    "result": "the fake reviewer failed", "session_id": "fake",
                    "total_cost_usd": 0.0, "permission_denials": []
                });
                print_stream(&failed.to_string());
                Ok(ExitCode::FAILURE)
            }
            "budget" => Ok(print_budget_stop()),
            other => Err(format!(
                "review/{}-{n}.json: unknown mode {other:?}",
                repo.replace('/', "-")
            )),
        };
        if let Some(log) = &log {
            append(
                Path::new(log),
                &json!({"pid": std::process::id(), "end": now_ms()}),
            )?;
        }
        answered
    }
}

/// The setup call (user-flow P1 Task 3, fact F6): it reads
/// `$FAKE_CLAUDE_FIXTURES/setup/<owner>-<name>.json` when it is there, `{mode?, answer?,
/// delayMs?, windows?}`, logs its call as a rating does, prints the init line and the event,
/// then by `mode`: `ok` (also with no file) a `structured_output` of `answer`, or with no
/// `answer` each key the `--json-schema` requires as null (`checks` and `parts` as `[]`), exit
/// 0; `error` an error result, exit 1; `budget` the cost cap's stop, exit 1.
mod setup {
    use std::fs;
    use std::path::Path;
    use std::process::ExitCode;
    use std::time::Duration;

    use serde_json::{Map, Value, json};

    use super::{
        append, entry, now_ms, print_budget_stop, print_prelude, print_stream, rate_limit_event,
    };

    /// The setup call's first line, up to its repository.
    const LEAD: &str = "Fill the gaps in the setup of the repository ";

    /// `<repo>` of the prompt's first line, "Fill the gaps in the setup of the repository
    /// <repo>: …".
    pub fn repo_of(prompt: &str) -> Option<String> {
        let rest = prompt.lines().next()?.strip_prefix(LEAD)?;
        Some(rest.split_once(':')?.0.to_owned())
    }

    /// One setup call for `repo`, whose `--json-schema` is `schema`.
    pub fn answer(
        args: &[String],
        prompt: &str,
        schema: &str,
        repo: &str,
    ) -> Result<ExitCode, String> {
        let fixture = fixture(repo)?;
        let log = std::env::var_os("FAKE_CLAUDE_LOG");
        if let Some(log) = &log {
            append(Path::new(log), &entry(args, prompt))?;
        }
        if let Some(delay) = fixture.get("delayMs").and_then(Value::as_u64) {
            std::thread::sleep(Duration::from_millis(delay));
        }
        print_prelude(args, rate_limit_event(&fixture).as_ref());
        let answered = match fixture.get("mode").and_then(Value::as_str).unwrap_or("ok") {
            "ok" => {
                let answer = match fixture.get("answer") {
                    Some(answer) => answer.clone(),
                    None => empty_answer(schema)?,
                };
                let result = json!({
                    "type": "result", "subtype": "success", "is_error": false,
                    "result": "set up", "session_id": "fake", "total_cost_usd": 0.009,
                    "usage": {"input_tokens": 40, "output_tokens": 12},
                    "permission_denials": [], "structured_output": answer
                });
                print_stream(&result.to_string());
                Ok(ExitCode::SUCCESS)
            }
            "error" => {
                let failed = json!({
                    "type": "result", "subtype": "error_during_execution", "is_error": true,
                    "result": "the fake setup call failed", "session_id": "fake",
                    "total_cost_usd": 0.0, "permission_denials": []
                });
                print_stream(&failed.to_string());
                Ok(ExitCode::FAILURE)
            }
            "budget" => Ok(print_budget_stop()),
            other => Err(format!(
                "setup/{}.json: unknown mode {other:?}",
                repo.replace('/', "-")
            )),
        };
        if let Some(log) = &log {
            append(
                Path::new(log),
                &json!({"pid": std::process::id(), "end": now_ms()}),
            )?;
        }
        answered
    }

    /// The fixture of `repo`, or an empty object when there is none.
    fn fixture(repo: &str) -> Result<Map<String, Value>, String> {
        let Some(dir) = std::env::var_os("FAKE_CLAUDE_FIXTURES") else {
            return Ok(Map::new());
        };
        let path = Path::new(&dir)
            .join("setup")
            .join(format!("{}.json", repo.replace('/', "-")));
        match fs::read_to_string(&path) {
            Ok(text) => {
                serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
            Err(error) => Err(format!("{}: {error}", path.display())),
        }
    }

    /// Each key `schema` requires, null (a list key `[]`).
    fn empty_answer(schema: &str) -> Result<Value, String> {
        let schema: Value =
            serde_json::from_str(schema).map_err(|error| format!("--json-schema: {error}"))?;
        let mut answer = Map::new();
        for key in schema["required"].as_array().into_iter().flatten() {
            let key = key.as_str().ok_or("a required key is no text")?;
            let empty = if schema["properties"][key]["type"] == "array" {
                json!([])
            } else {
                Value::Null
            };
            answer.insert(key.to_owned(), empty);
        }
        Ok(Value::Object(answer))
    }
}

/// The issue draft's call (user-flow P3 Task 8, D12): it reads
/// `$FAKE_CLAUDE_FIXTURES/draft/<owner>-<name>.json` when it is there, `{mode?, answer?,
/// delayMs?, windows?}`, logs its call as a rating does, prints the init line and the event,
/// then by `mode`: `ok` (also with no file) a `structured_output` of `answer`, or with no
/// `answer` the draft of the fenced words: the title their first line (at most 80
/// characters), the What the words, one "Done when" check "<title> works.", exit 0; `error`
/// an error result, exit 1.
mod draft {
    use std::fs;
    use std::path::Path;
    use std::process::ExitCode;
    use std::time::Duration;

    use serde_json::{Map, Value, json};

    use super::{append, entry, now_ms, print_prelude, print_stream, rate_limit_event};

    /// The draft call's first line, up to its repository.
    const LEAD: &str = "Draft a GitHub issue for the repository ";

    /// `<repo>` of the prompt's first line, "Draft a GitHub issue for the repository <repo>
    /// from …".
    pub fn repo_of(prompt: &str) -> Option<String> {
        let rest = prompt.lines().next()?.strip_prefix(LEAD)?;
        Some(rest.split_once(' ')?.0.to_owned())
    }

    /// The words between the prompt's first data fence's lines.
    fn words_of(prompt: &str) -> String {
        let mut lines = prompt
            .lines()
            .skip_while(|line| !line.starts_with("<data id="));
        lines.next();
        let words: Vec<&str> = lines
            .take_while(|line| !line.starts_with("</data id="))
            .collect();
        words.join("\n")
    }

    /// One draft call for `repo`.
    pub fn answer(args: &[String], prompt: &str, repo: &str) -> Result<ExitCode, String> {
        let fixture = fixture(repo)?;
        let log = std::env::var_os("FAKE_CLAUDE_LOG");
        if let Some(log) = &log {
            append(Path::new(log), &entry(args, prompt))?;
        }
        if let Some(delay) = fixture.get("delayMs").and_then(Value::as_u64) {
            std::thread::sleep(Duration::from_millis(delay));
        }
        print_prelude(args, rate_limit_event(&fixture).as_ref());
        let answered = match fixture.get("mode").and_then(Value::as_str).unwrap_or("ok") {
            "ok" => {
                let answer = fixture.get("answer").cloned().unwrap_or_else(|| {
                    let words = words_of(prompt);
                    let title: String = words
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .take(80)
                        .collect();
                    json!({
                        "title": title,
                        "what": words,
                        "doneWhen": [format!("{title} works.")],
                    })
                });
                let result = json!({
                    "type": "result", "subtype": "success", "is_error": false,
                    "result": "drafted", "session_id": "fake", "total_cost_usd": 0.004,
                    "usage": {"input_tokens": 30, "output_tokens": 20},
                    "permission_denials": [], "structured_output": answer
                });
                print_stream(&result.to_string());
                Ok(ExitCode::SUCCESS)
            }
            "error" => {
                let failed = json!({
                    "type": "result", "subtype": "error_during_execution", "is_error": true,
                    "result": "the fake draft call failed", "session_id": "fake",
                    "total_cost_usd": 0.0, "permission_denials": []
                });
                print_stream(&failed.to_string());
                Ok(ExitCode::FAILURE)
            }
            other => Err(format!(
                "draft/{}.json: unknown mode {other:?}",
                repo.replace('/', "-")
            )),
        };
        if let Some(log) = &log {
            append(
                Path::new(log),
                &json!({"pid": std::process::id(), "end": now_ms()}),
            )?;
        }
        answered
    }

    /// The fixture of `repo`, or an empty object when there is none.
    fn fixture(repo: &str) -> Result<Map<String, Value>, String> {
        let Some(dir) = std::env::var_os("FAKE_CLAUDE_FIXTURES") else {
            return Ok(Map::new());
        };
        let path = Path::new(&dir)
            .join("draft")
            .join(format!("{}.json", repo.replace('/', "-")));
        match fs::read_to_string(&path) {
            Ok(text) => {
                serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
            Err(error) => Err(format!("{}: {error}", path.display())),
        }
    }
}

/// The Worker forms, as `claude` 2.1.317 answered them in Plan 2A's claims (spec,
/// Verification claims, "Results so far"), with 2.1.318's ended turn (the real try):
///
/// - `--bg`, with `--name <n>`, `--worktree <w>`, `--model <m>`, `--effort <e>` and
///   `--permission-mode <p>` each optional, reads the prompt on stdin. It refuses a cwd with no
///   `projects[<cwd>].hasTrustDialogAccepted: true` in `$CLAUDE_CONFIG_DIR/.claude.json`
///   ("Workspace not trusted …" on stderr, exit 1; claim 2). Else it adds a row (`cwd` the
///   clone, `pid` null, `busy`/`working`), makes `<cwd>/.claude/worktrees/<w>` (a git
///   worktree on `worktree-<w>` when the clone is a git repository; an existing
///   one is reused, claim 8), detaches a fake Worker (a session of its own) and prints
///   `backgrounded · <id> · <name>` first, then four hint lines (claim 7). A `--model` other
///   than `haiku`, `sonnet`, `opus` or `fable`, an `--effort` other than `low`, `medium`,
///   `high`, `xhigh` or `max`, or a `--settings` that is no JSON object, is exit 2. Without
///   `--name` the name is made from the prompt's first line.
/// - The fake Worker plays `$FAKE_CLAUDE_FIXTURES/workers/<name>.json`, `{mode?, turns:
///   [{delayMs, text, pending?: {tool, input}}], onResume?: [turn…]}` (none: one turn
///   "DONE: <the prompt's first line>"). It writes its pid to `fake-pids` first, then sets
///   the row's `pid` and its `cwd` to the worktree. Per turn: `busy`/`working`, `delayMs`, one
///   `assistant` entry in `<config>/projects/<slug of its cwd>/<sessionId>.jsonl` (after
///   the prompt's `user` entry and an `api-request-blob` per turn; thinking, text and a
///   `tool_use` each their own entry under one message id: [`Transcript`]), then the ended
///   turn as 2.1.318 shows it, `idle`/`blocked` with no `waitingFor` (the fake's own `_ended`
///   mark set, which `stop` reads), or with `settled: true` `idle`/`working` after a `system`
///   `turn_duration` line (2.1.318 in the 2B try, as a booting row shows); a `pending` turn adds a `tool_use` and leaves the row
///   `waiting`/`blocked`/`"input needed"` (claim 5, auto mode) until the next turn, which
///   first answers the call with a `tool_result`; a `needs: "<text>"` turn (F8) adds no
///   `tool_use`, writes `<config>/jobs/<row id>/state.json` `{cwd, needs}` (`""`: a state with
///   no `needs`) and leaves the row `waiting`/`blocked`/`"permission prompt"` until the next
///   turn, which deletes that state; a `blocked: true` turn adds a `tool_use`
///   too (its `pending`, else a `Bash` call) and leaves the row `idle`/`blocked` with no
///   `waitingFor` (the Mac's held call in claim 1): only the pending call tells it from an
///   ended turn. A turn's `commit: "<message>"` first makes an empty commit with that
///   message in the folder the Worker plays in (a fixed author and date, as `e2e-app`'s clones
///   commit), and the mark `{head}` in its `text` reads that folder's `HEAD`, 7 hex digits:
///   a `READY:` or `FIXED:` line names the commit as a real Worker's does (user-flow P2 Task
///   16). A code result (`READY:`, `QA: … @`, `FIXED:`) that names a commit `origin/main`
///   already holds, with no `No code:` line, names the Worker's own commit instead: one empty
///   commit beyond `origin/main` made first when `HEAD` has none ([`worker_commit`], issue
///   #90: the engine publishes no branch without a commit). `waitingFor` is in a row only with a word. After the last turn it lives on
///   (for at most [`LIFETIME`]) until `stop`. `mode`: `ok` (the default); `no-id`: a line on stderr, exit 1, no row, no Worker;
///   `late-row`: the row shows 15 s after the start; `slow-row` (a start's and a resume
///   copy's): the row shows at once
///   without its `sessionId`, which comes 5 s later; `slow-id` (a resume copy's): the row shows
///   at once and the id is printed 3 s later. A fixture's `starts: [..]`: the k-th
///   `--bg` start of that name plays the k-th entry's keys over the fixture's, the last entry
///   again after that.
/// - Every resume form plays the turns of the fixture's `replies: [{startsWith, turns}]`
///   entry with the longest `startsWith` the stdin's first non-empty line starts with (Plan 2B: an Allow, a
///   Deny, the `qa:` lines, a message), else its `onResume` (none: one turn "continued:
///   <stdin's first line>").
/// - `--bg --resume <sessionId>` with no other flag, of a stopped row: the row goes live
///   again under its id and name, and stderr says "note: woke session <id> with its saved
///   options (--name, --permission-mode, --model)." (2.1.318, Plan 2B Task 1 claim 4). With
///   a flag (`--allowedTools <rule> --` among them), or of a live row: a copy (fact 7), a new
///   row with a new id and sessionId, `cwd` the folder it ran in, the `--name` given or one
///   made from the prompt; its transcript starts with the original's entries; it prints
///   `backgrounded · <new> · <the --name given>` (`backgrounded · <new>` without one), and
///   its note "background session <old> keeps its own saved options, so the flags you passed
///   started a copy as <new>. Without flags, the same command continues <old> itself." goes
///   to stderr (claim 3); the old row is untouched. A resume checks no trust (a copy in a
///   worktree only its clone trusted started, 2026-11-04). Of a row that is gone, with a
///   transcript: the session goes on under the same id (claim 14), named from the prompt.
///   Either way, a call the transcript left open is answered first, an `is_error`
///   `tool_result` "[Tool call interrupted: the session ended before this call's result
///   was recorded, so its outcome is unknown. …]" ([`INTERRUPTED`], claim 3).
/// - `agents --json` prints the live rows as a JSON array, `--all` the stopped ones too and
///   one interactive row with no `id` (2.1.318's shape).
/// - `stop <id>` kills the Worker and leaves the row `pid: null`, `status: null`, its `cwd`
///   the clone again, and `state: done` when its turn had ended (the `_ended` mark), else
///   `state: stopped` (a row a test marked `_unstoppable` stays as it is: exit 1; one marked
///   `_slowstop` does so on its first stop only, which hangs 5 s first);
///   `agents` without `--all` hides it. `rm <id>` kills it and drops the row, its worktree
///   and the worktree's branch when the worktree is clean, and keeps all of it, exit 1, with
///   the real tool's words (fact F11, user-flow P2): a commit on no remote is "kept … claude rm
///   <id> --discard-unpushed <sha>@<worktree id>", and `rm <id> --discard-unpushed <that
///   value>` drops it all; uncommitted changes are "kept … The worktree has uncommitted
///   changes …" ([`rm`]). Both take an id only: a name, or an unknown id, is "No job matching
///   …", exit 1 (fact 6).
///
/// Each of these calls appends one line to `$FAKE_CLAUDE_LOG` before it answers: `{argv,
/// cwd, stdin, pid, start, worker, model, effort, settings, env: {CLAUDE_CONFIG_DIR}}`,
/// `worker` the started fake Worker's pid or null, `model`, `effort` and `settings` (parsed)
/// the call's flags or null.
#[cfg(unix)]
mod worker_forms {
    use std::fs::{self, OpenOptions};
    use std::hash::{BuildHasher as _, Hasher as _, RandomState};
    use std::io::{self, Read as _, Write as _};
    use std::os::unix::process::CommandExt as _;
    use std::path::{Path, PathBuf};
    use std::process::{Command, ExitCode, Stdio};
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};
    use testkit::workers;

    use super::{append, now_ms};

    /// How long a fake Worker lives at most: a backstop for a test that never ends it.
    pub const LIFETIME: Duration = Duration::from_secs(3600);
    /// The version every transcript entry names.
    const VERSION: &str = "2.1.318";
    /// Each assistant message's `usage`, in the real format's keys (issue #96): its `*_tokens`
    /// sum to 1 000.
    const USAGE: &str = r#"{"input_tokens": 10, "cache_creation_input_tokens": 90,
        "cache_read_input_tokens": 800, "output_tokens": 100,
        "cache_creation": {"ephemeral_5m_input_tokens": 90, "ephemeral_1h_input_tokens": 0},
        "service_tier": "standard"}"#;
    /// `late-row`'s wait before the row shows.
    const LATE_ROW: Duration = Duration::from_secs(15);
    /// The `tool_result` a resume writes for a call the transcript left open: 2.1.318's
    /// words (Plan 2B Task 1, claim 3).
    const INTERRUPTED: &str = "[Tool call interrupted: the session ended before this call's \
                               result was recorded, so its outcome is unknown. Check whether \
                               it took effect before relying on it or running it again.]";
    /// `slow-row`'s wait before the row's `sessionId` shows.
    const SLOW_ROW: Duration = Duration::from_secs(5);
    /// The hint lines `--bg` prints after its first line.
    const HINTS: [&str; 4] = [
        "  claude agents          list background sessions",
        "  claude attach <name>   open this one",
        "  claude logs <name>     show its screen",
        "  claude stop <id>       stop it",
    ];

    /// What a call answers, logged before it is printed.
    struct Answer {
        stdout: String,
        stderr: String,
        code: u8,
        worker: Option<u32>,
    }

    impl Answer {
        fn failed(stderr: String) -> Self {
            Self {
                stdout: String::new(),
                stderr,
                code: 1,
                worker: None,
            }
        }
    }

    /// Whether `args` is a Worker form (or the fake Worker itself).
    pub fn is_worker_form(args: &[String]) -> bool {
        matches!(
            args.first().map(String::as_str),
            Some("agents" | "stop" | "rm" | "__play")
        ) || args.iter().any(|arg| arg == "--bg")
    }

    /// One Worker form; an error is a usage error, exit 2.
    pub fn run(args: &[String]) -> Result<ExitCode, String> {
        let config = PathBuf::from(
            std::env::var_os("CLAUDE_CONFIG_DIR").ok_or("CLAUDE_CONFIG_DIR is not set")?,
        );
        if args.first().map(String::as_str) == Some("__play") {
            let spec = args.get(1).ok_or("__play without its spec")?;
            let spec: Value =
                serde_json::from_str(spec).map_err(|error| format!("__play: {error}"))?;
            play(&config, &spec).map_err(|error| format!("__play: {error}"))?;
            return Ok(ExitCode::SUCCESS);
        }
        let reads_stdin = args.iter().any(|arg| arg == "--bg");
        let mut stdin = String::new();
        if reads_stdin {
            std::io::stdin()
                .read_to_string(&mut stdin)
                .map_err(|error| format!("stdin: {error}"))?;
        }
        let answer = match args.first().map(String::as_str) {
            Some("agents") => agents(&config, args)?,
            Some("stop") => stop(&config, args)?,
            Some("rm") => rm(&config, args)?,
            _ => background(&config, args, &stdin)?,
        };
        if let Some(log) = std::env::var_os("FAKE_CLAUDE_LOG") {
            append(
                Path::new(&log),
                &entry(args, &stdin, answer.worker, &config),
            )?;
        }
        print!("{}", answer.stdout);
        eprint!("{}", answer.stderr);
        Ok(ExitCode::from(answer.code))
    }

    /// The log line of a Worker form.
    fn entry(args: &[String], stdin: &str, worker: Option<u32>, config: &Path) -> Value {
        let logged_argv: Vec<String> = std::env::args()
            .take(1)
            .chain(args.iter().cloned())
            .collect();
        // The session's flags as the engine passed them (null when absent); `settings` parsed,
        // as the real tool reads it.
        let flag = |name: &str| {
            args.iter()
                .position(|arg| arg == name)
                .and_then(|at| args.get(at + 1))
        };
        let settings = flag("--settings").and_then(|text| serde_json::from_str::<Value>(text).ok());
        json!({
            "argv": logged_argv,
            "cwd": std::env::current_dir().ok(),
            "stdin": stdin,
            "pid": std::process::id(),
            "start": now_ms(),
            "worker": worker,
            "model": flag("--model"),
            "effort": flag("--effort"),
            "settings": settings,
            "env": {"CLAUDE_CONFIG_DIR": config},
        })
    }

    /// The `--model` words a `--bg` call takes (2.1.323, [C5]: each ran on its model).
    const MODELS: [&str; 4] = ["haiku", "sonnet", "opus", "fable"];
    /// The `--effort` words a `--bg` call takes.
    const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

    /// The flags of a `--bg` call.
    #[derive(Default)]
    struct Flags {
        name: Option<String>,
        worktree: Option<String>,
        resume: Option<String>,
        /// Any flag but `--bg` and `--resume` was given: a resume makes a copy.
        any: bool,
    }

    fn flags(args: &[String]) -> Result<Flags, String> {
        let mut flags = Flags::default();
        let mut rest = args.iter();
        while let Some(arg) = rest.next() {
            let mut value = || {
                rest.next()
                    .cloned()
                    .ok_or_else(|| format!("{arg} without a value"))
            };
            match arg.as_str() {
                "--bg" | "--" => continue,
                "--resume" => {
                    flags.resume = Some(value()?);
                    continue;
                }
                "--name" => flags.name = Some(value()?),
                "--worktree" => flags.worktree = Some(value()?),
                "--model" => {
                    let model = value()?;
                    if !MODELS.contains(&model.as_str()) {
                        return Err(format!("--model {model:?}: not one of {MODELS:?}"));
                    }
                }
                "--effort" => {
                    let effort = value()?;
                    if !EFFORTS.contains(&effort.as_str()) {
                        return Err(format!("--effort {effort:?}: not one of {EFFORTS:?}"));
                    }
                }
                "--settings" => {
                    let settings = value()?;
                    let parsed: Value = serde_json::from_str(&settings)
                        .map_err(|error| format!("--settings {settings:?}: {error}"))?;
                    if !parsed.is_object() {
                        return Err(format!("--settings {settings:?}: not an object"));
                    }
                }
                "--permission-mode" | "--allowedTools" => {
                    value()?;
                }
                other => return Err(format!("not a flag the engine passes: {other:?}")),
            }
            flags.any = true;
        }
        Ok(flags)
    }

    /// A `--bg` call: a start, or a `--resume`.
    fn background(config: &Path, args: &[String], prompt: &str) -> Result<Answer, String> {
        let flags = flags(args)?;
        let cwd = std::env::current_dir().map_err(|error| format!("cwd: {error}"))?;
        match &flags.resume {
            Some(session) => resume(config, &flags, session, prompt, &cwd),
            None => start(config, &flags, prompt, &cwd),
        }
    }

    fn start(config: &Path, flags: &Flags, prompt: &str, cwd: &Path) -> Result<Answer, String> {
        if !workers::is_trusted(config, cwd) {
            return Ok(Answer::failed(format!(
                "Workspace not trusted: {}. Run claude in this folder once and accept the \
                 trust prompt.\n",
                cwd.display()
            )));
        }
        let name = flags.name.clone().unwrap_or_else(|| name_of(prompt));
        let fixture = start_fixture(config, &name, fixture(&name, prompt)?)?;
        let mode = fixture["mode"].as_str().unwrap_or("ok");
        if mode == "no-id" {
            return Ok(Answer::failed(
                "fake-claude: the background session did not start\n".to_owned(),
            ));
        }
        let live = match &flags.worktree {
            Some(worktree) => {
                let folder = cwd.join(".claude/worktrees").join(worktree);
                if !folder.exists() && cwd.join(".git/HEAD").is_file() {
                    git_worktree(cwd, &folder, worktree);
                }
                fs::create_dir_all(&folder).map_err(|error| format!("worktree: {error}"))?;
                folder
            }
            None => cwd.to_path_buf(),
        };
        let session = new_uuid();
        let id = id_of(&session);
        let row = row(&id, &session, &name, cwd, &live, flags.worktree.is_some());
        let mut spec = json!({
            "id": id, "sessionId": session, "live": live, "prompt": prompt,
            "transcript": workers::transcript_path(config, &live, &session),
            "turns": fixture["turns"],
        });
        match mode {
            "late-row" => spec["insert"] = row,
            "slow-row" => {
                let mut row = row;
                row["sessionId"] = Value::Null;
                spec["fillSession"] = json!(true);
                insert(config, row)?;
            }
            "ok" | "slow-id" => insert(config, row)?,
            other => return Err(format!("workers/{name}.json: unknown mode {other:?}")),
        }
        let worker = spawn(&spec, &live)?;
        Ok(Answer {
            stdout: backgrounded(&id, Some(&name)),
            stderr: String::new(),
            code: 0,
            worker: Some(worker),
        })
    }

    /// A fixture's `resumeDelayMs` keeps a resume of its row in flight, so a test sees a second.
    fn hold_the_resume(old: Option<&Value>, prompt: &str) -> Result<(), String> {
        if let Some(name) = old.and_then(|row| row["name"].as_str())
            && let Some(delay) = fixture(name, prompt)?
                .get("resumeDelayMs")
                .and_then(Value::as_u64)
        {
            std::thread::sleep(Duration::from_millis(delay));
        }
        Ok(())
    }

    fn resume(
        config: &Path,
        flags: &Flags,
        session: &str,
        prompt: &str,
        cwd: &Path,
    ) -> Result<Answer, String> {
        // No trust check: the real tool started a flagged copy in a worktree only its clone
        // trusted (2026-11-04).
        let rows = workers::read_rows(config).map_err(|error| error.to_string())?;
        let old = rows
            .iter()
            .find(|row| row["sessionId"].as_str() == Some(session))
            .cloned();
        let transcript = workers::find_transcript(config, session);
        hold_the_resume(old.as_ref(), prompt)?;
        let stopped = old.as_ref().is_some_and(|row| row["_stopped"] == true);
        if old.is_none() && transcript.is_none() {
            return Ok(Answer::failed(format!(
                "No conversation found with session ID: {session}\n"
            )));
        }
        if !flags.any && (stopped || old.is_none()) {
            // The same session goes on: a stopped row under its id and name, a gone one
            // under the id of its sessionId, named from the prompt (claim 14).
            let id = id_of(session);
            let (name, live) = match &old {
                Some(row) => (
                    row["name"].as_str().unwrap_or_default().to_owned(),
                    PathBuf::from(row["_live"].as_str().unwrap_or_default()),
                ),
                None => (name_of(prompt), cwd.to_path_buf()),
            };
            let turns = on_resume(&name, prompt)?;
            match &old {
                Some(_) => {
                    workers::update_rows(config, |rows| {
                        if let Some(row) = rows.iter_mut().find(|row| row["id"] == json!(id)) {
                            words(row, "busy", "working", None);
                            row["_stopped"] = json!(false);
                            // The resumed turn is going on: a stop now is no ended turn's.
                            row["_ended"] = json!(false);
                        }
                    })
                    .map_err(|error| error.to_string())?;
                }
                None => insert(config, row(&id, session, &name, cwd, &live, false))?,
            }
            let spec = json!({
                "id": id, "sessionId": session, "live": live, "prompt": prompt,
                "transcript": transcript
                    .unwrap_or_else(|| workers::transcript_path(config, &live, session)),
                "turns": turns,
            });
            let worker = spawn(&spec, &live)?;
            // 2.1.318 (Plan 2B Task 1, claim 4): a stopped row wakes with its saved options.
            let stderr = if old.is_some() {
                format!(
                    "note: woke session {id} with its saved options (--name, \
                     --permission-mode, --model).\n"
                )
            } else {
                String::new()
            };
            return Ok(Answer {
                stdout: backgrounded(&id, Some(&name)),
                stderr,
                code: 0,
                worker: Some(worker),
            });
        }
        // A copy (fact 7): a new id and sessionId, the old row untouched. Its transcript
        // starts with the original's entries (seen 2026-11-04), so its tail shows the old
        // last assistant text until the new turn lands.
        let copy_session = new_uuid();
        let copy = id_of(&copy_session);
        let name = flags.name.clone().unwrap_or_else(|| name_of(prompt));
        let played = old
            .as_ref()
            .and_then(|row| row["name"].as_str())
            .map_or_else(|| name.clone(), str::to_owned);
        let turns = on_resume(&played, prompt)?;
        let copy_transcript = workers::transcript_path(config, cwd, &copy_session);
        if let Some(original) = &transcript {
            copy_entries(original, &copy_transcript, &copy_session)
                .map_err(|error| format!("the copy's transcript: {error}"))?;
        }
        let mut copy_row = row(&copy, &copy_session, &name, cwd, cwd, false);
        let mut spec = json!({
            "id": copy, "sessionId": copy_session, "live": cwd, "prompt": prompt,
            "transcript": copy_transcript,
            "turns": turns,
        });
        // `slow-row` holds a copy's sessionId back as a start's (a resume's row wait).
        if fixture(&played, prompt)?["mode"] == "slow-row" {
            copy_row["sessionId"] = Value::Null;
            spec["fillSession"] = json!(true);
        }
        insert(config, copy_row)?;
        let worker = spawn(&spec, cwd)?;
        // `slow-id` holds a copy's printed id back: its row is listed before the call ends.
        if fixture(&played, prompt)?["mode"] == "slow-id" {
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
        let old_id = old
            .as_ref()
            .and_then(|row| row["id"].as_str())
            .map_or_else(|| id_of(session), str::to_owned);
        // 2.1.318 (Plan 2B Task 1, claim 3): a copy given `--name` prints it, and the note
        // says what a call without flags does.
        Ok(Answer {
            stdout: backgrounded(&copy, flags.name.as_deref()),
            stderr: format!(
                "note: background session {old_id} keeps its own saved options, so the flags \
                 you passed started a copy as {copy}. Without flags, the same command \
                 continues {old_id} itself.\n"
            ),
            code: 0,
            worker: Some(worker),
        })
    }

    /// Writes `original`'s entries to `copy`, each under the copy's sessionId.
    fn copy_entries(original: &Path, copy: &Path, session: &str) -> io::Result<()> {
        if let Some(folder) = copy.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut text = String::new();
        for line in fs::read_to_string(original)?.lines() {
            let Ok(mut entry) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if entry.get("sessionId").is_some() {
                entry["sessionId"] = json!(session);
            }
            text.push_str(&entry.to_string());
            text.push('\n');
        }
        fs::write(copy, text)
    }

    /// `agents --json [--all]`: the rows as a JSON array, the stopped ones with `--all` only.
    fn agents(config: &Path, args: &[String]) -> Result<Answer, String> {
        if !args.iter().any(|arg| arg == "--json") {
            return Err("agents without --json".to_owned());
        }
        let all = args.iter().any(|arg| arg == "--all");
        let mut rows: Vec<Value> = workers::read_rows(config)
            .map_err(|error| error.to_string())?
            .iter()
            .filter(|row| all || row["_stopped"] != true)
            .map(workers::public)
            .collect();
        if all {
            rows.push(interactive_row(config));
        }
        Ok(Answer {
            stdout: format!("{}\n", Value::Array(rows)),
            stderr: String::new(),
            code: 0,
            worker: None,
        })
    }

    /// The interactive session `--all` lists beside the Workers, in claude 2.1.318's shape:
    /// no `id` (the 2A real try), so no `stop` or `rm` reaches it.
    fn interactive_row(config: &Path) -> Value {
        json!({
            "pid": std::process::id(), "cwd": config, "kind": "interactive",
            "startedAt": 1_793_776_994_883_u64,
            "sessionId": "0f1e2d3c-9999-4a01-8a01-000000000999",
            "name": "fake-interactive", "status": "busy",
        })
    }

    /// What `stop` did to its row.
    #[derive(PartialEq, Eq)]
    enum Stop {
        /// Stopped.
        Stopped,
        /// Left as it was (`_unstoppable`).
        Refused,
        /// Left as it was after a 5 s hang (`_slowstop`, its first stop).
        Hung,
    }

    /// `stop <id>`: no pid, the clone as `cwd`, `status: null`; a row whose turn had ended
    /// shows `state: done`, one stopped mid-turn shows `state: stopped` (claim 7, and the
    /// real tool's rows of 2026-11-04).
    fn stop(config: &Path, args: &[String]) -> Result<Answer, String> {
        let id = args.get(1).ok_or("stop without an id")?;
        let found = workers::update_rows(config, |rows| {
            let row = rows.iter_mut().find(|row| row["id"] == json!(id))?;
            // A test's marks: a row whose stop does not take, as a hung session's; a row
            // whose first stop hangs 5 s and does not take (the mark goes), so a host can be
            // lost during it.
            if row["_unstoppable"] == true {
                return Some(Stop::Refused);
            }
            if row["_slowstop"] == true {
                row["_slowstop"] = json!(false);
                return Some(Stop::Hung);
            }
            if let Some(pid) = row["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok()) {
                workers::kill(pid);
            }
            // The fake's own mark, not the row's words: 2.1.318 shows an ended turn
            // `blocked`/`idle`, as the Mac showed a held call.
            let ended = row["_ended"] == true;
            row["pid"] = Value::Null;
            row["state"] = json!(if ended { "done" } else { "stopped" });
            row["status"] = Value::Null;
            if let Some(fields) = row.as_object_mut() {
                fields.remove("waitingFor");
            }
            row["cwd"] = row["_home"].clone();
            row["_stopped"] = json!(true);
            Some(Stop::Stopped)
        })
        .map_err(|error| error.to_string())?;
        if found == Some(Stop::Hung) {
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
        Ok(match found {
            Some(Stop::Refused | Stop::Hung) => Answer::failed(format!("could not stop {id}\n")),
            Some(Stop::Stopped) => Answer {
                stdout: format!("stopped {id}\n"),
                stderr: String::new(),
                code: 0,
                worker: None,
            },
            None => Answer::failed(format!("No job matching {id}\n")),
        })
    }

    /// `rm <id>` (facts F6, F7 and F11, `claude` 2.1.325): a clean worktree goes whole, its row
    /// with it; one that holds anything is kept whole, row and all, exit 1 "kept <id> — …" on
    /// stderr, in F11's words. For a git worktree (its `.git` there): a commit on its branch that
    /// no other branch and no remote holds is F11 a's refusal, which names the value
    /// `<HEAD's sha>@<32 hex of the worktree>` ([`discard_value`]); `rm <id>
    /// --discard-unpushed <that value>` drops the row, the worktree and its branch whatever
    /// they hold (another value: exit 1). Else `git status --porcelain --untracked-files=all`
    /// reading anything is F11 b's refusal (no value). Else its folder and its branch
    /// `worktree-<name>` go through `git` in the clone. A plain folder is clean when empty
    /// (F11 b's refusal else). A row's own `_rmRefusals: <n>` (a test writes it) makes its
    /// next `n` `rm`s refuse with [`RESTARTING`], the fake's words for F11's other refusal.
    fn rm(config: &Path, args: &[String]) -> Result<Answer, String> {
        let id = args.get(1).ok_or("rm without an id")?;
        let discard = match args.get(2).map(String::as_str) {
            Some("--discard-unpushed") => {
                Some(args.get(3).ok_or("--discard-unpushed without its value")?)
            }
            Some(other) => return Err(format!("rm: unknown argument {other}")),
            None => None,
        };
        let removed = workers::update_rows(config, |rows| {
            let at = rows.iter().position(|row| row["id"] == json!(id))?;
            let refusals = rows[at]["_rmRefusals"].as_u64().unwrap_or(0);
            if refusals > 0 {
                rows[at]["_rmRefusals"] = json!(refusals - 1);
                return Some(Err(RESTARTING.replace("<id>", id)));
            }
            let worktree = rows[at]["_worktree"].as_str().map(PathBuf::from);
            if let Some(worktree) = worktree.as_deref() {
                let kept = match discard {
                    Some(value) if Some(value.as_str()) == discard_value(worktree).as_deref() => {
                        None
                    }
                    Some(value) => Some(format!(
                        "kept {id} — {value} does not name its worktree's unpushed commit\n"
                    )),
                    None => refusal(id, worktree),
                };
                if let Some(kept) = kept {
                    return Some(Err(kept));
                }
            }
            let row = rows.remove(at);
            if let Some(pid) = row["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok()) {
                workers::kill(pid);
            }
            if let Some(worktree) = worktree {
                remove_worktree(&worktree);
            }
            Some(Ok(()))
        })
        .map_err(|error| error.to_string())?;
        Ok(match removed {
            Some(Ok(())) => Answer {
                stdout: format!("removed {id}\n"),
                stderr: String::new(),
                code: 0,
                worker: None,
            },
            Some(Err(kept)) => Answer::failed(kept),
            None => Answer::failed(format!("No job matching {id}\n")),
        })
    }

    /// The fake's words for F11's other refusal (the real tool's are not known): a relay copy
    /// and its original share a worktree, and a plain retry worked.
    const RESTARTING: &str = "kept <id> — the session may be restarting. Try again in a moment.\n";

    /// What `rm <id>` keeps `worktree` for, in F11's words (its "…" parts are the fake's):
    /// unpushed commits (a), else uncommitted changes (b); none when it is clean.
    fn refusal(id: &str, worktree: &Path) -> Option<String> {
        let at = worktree.display();
        if let Some(value) = discard_value(worktree) {
            let name = worktree
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let count = unpushed(worktree).len();
            let (sha7, message) = git_out(worktree, &["log", "-1", "--format=%h%x09%s"])
                .and_then(|line| {
                    line.trim()
                        .split_once('\t')
                        .map(|(sha, message)| (sha.to_owned(), message.to_owned()))
                })
                .unwrap_or_default();
            let commits = if count == 1 {
                "1 unpushed commit".to_owned()
            } else {
                format!("{count} unpushed commits")
            };
            return Some(format!(
                "kept {id} — its worktree is still at “{at}”\n{commits} on “worktree-{name}”: \
                 {sha7} “{message}”. It exists on no remote, so deleting the worktree would lose \
                 it.\npush it and run 'claude rm {id}' again, or discard the worktree and its \
                 commits: claude rm {id} --discard-unpushed {value}\n"
            ));
        }
        (!clean(worktree)).then(|| {
            format!(
                "kept {id} — its worktree is still at “{at}”. The worktree has uncommitted \
                 changes. Deleting it would lose them.\ncommit or stash them and run 'claude rm \
                 {id}' again, or remove the session from 'claude agents' (ctrl+x twice) to \
                 discard them\n"
            )
        })
    }

    /// The commits of git worktree `worktree` that no other branch and no remote holds (its
    /// own branch `worktree-<name>` aside); none for a folder that is no git worktree.
    fn unpushed(worktree: &Path) -> Vec<String> {
        if !worktree.join(".git").exists() {
            return Vec::new();
        }
        let name = worktree
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let exclude = format!("--exclude=worktree-{name}");
        git_out(
            worktree,
            &[
                "rev-list",
                "HEAD",
                "--not",
                &exclude,
                "--branches",
                "--remotes",
            ],
        )
        .map(|out| out.lines().map(str::to_owned).collect())
        .unwrap_or_default()
    }

    /// F11 a's value for `worktree`: its `HEAD`'s sha, `@`, 32 hex of its path; none when it
    /// keeps no unpushed commit.
    fn discard_value(worktree: &Path) -> Option<String> {
        if unpushed(worktree).is_empty() {
            return None;
        }
        let head = git_out(worktree, &["rev-parse", "HEAD"])?;
        let hash = |seed: u8| {
            let mut hasher = std::hash::DefaultHasher::new();
            std::hash::Hash::hash(&(seed, worktree), &mut hasher);
            hasher.finish()
        };
        Some(format!("{}@{:016x}{:016x}", head.trim(), hash(1), hash(2)))
    }

    /// The mark a turn's text names its folder's `HEAD` by.
    const HEAD_MARK: &str = "{head}";

    /// The message of the commit a fake Worker makes for a code result ([`worker_commit`]).
    const WORKER_COMMIT: &str = "the Worker's change";

    /// The commit a fake Worker's code result names (issue #90: the engine publishes only a
    /// branch with a commit beyond `origin`'s default branch). `text` ends on a `READY: <sha>`,
    /// `QA: <url> @ <sha>` or `FIXED: <sha>` line, and `<sha>` is a commit the folder's
    /// `origin/main` already holds (the fixtures name the clone's first commit, `5f06c59`): the
    /// fake makes sure the folder has a commit of its own beyond `origin/main` (one empty
    /// commit, [`WORKER_COMMIT`], when `HEAD` has none) and names its `HEAD` in that line, as a
    /// real Worker names the commit it made. A text with a `No code:` line (a result that is not
    /// code), a line that names another commit, and a folder with no `origin/main` stay as
    /// they are.
    fn worker_commit(folder: &Path, text: &str) -> io::Result<String> {
        let Some(last) = text.lines().rev().find(|line| !line.trim().is_empty()) else {
            return Ok(text.to_owned());
        };
        let line = last.trim();
        let sha = line
            .strip_prefix("READY:")
            .or_else(|| line.strip_prefix("FIXED:"))
            .or_else(|| {
                line.strip_prefix("QA:")
                    .and_then(|rest| rest.rsplit_once(" @ "))
                    .map(|(_, sha)| sha)
            })
            .map(str::trim);
        let base = "refs/remotes/origin/main";
        let held_by_base = |commit: &str| {
            std::process::Command::new("git")
                .args(["merge-base", "--is-ancestor", commit, base])
                .current_dir(folder)
                .output()
                .is_ok_and(|out| out.status.success())
        };
        let Some(sha) =
            sha.filter(|sha| sha.len() >= 7 && sha.bytes().all(|b| b.is_ascii_hexdigit()))
        else {
            return Ok(text.to_owned());
        };
        if text.lines().any(|line| line.trim().starts_with("No code:"))
            || git_out(folder, &["rev-parse", "--verify", "-q", base]).is_none()
            || !held_by_base(sha)
        {
            return Ok(text.to_owned());
        }
        if held_by_base("HEAD") {
            commit_empty(folder, WORKER_COMMIT)?;
        }
        let head = git_out(folder, &["rev-parse", "--short=7", "HEAD"])
            .ok_or_else(|| io::Error::other("the folder has no HEAD"))?;
        let renamed = last.replacen(sha, head.trim(), 1);
        Ok(match text.rfind(last) {
            Some(at) => format!("{}{}{}", &text[..at], renamed, &text[at + last.len()..]),
            None => text.to_owned(),
        })
    }

    /// An empty commit of `message` in the git folder `cwd`, as `e2e-app`'s clones commit: no
    /// system or global config, a fixed author and date (its SHA depends on its parent alone).
    fn commit_empty(cwd: &Path, message: &str) -> io::Result<()> {
        let date = "2026-11-01T12:00:00Z";
        let out = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=acme-demo",
                "-c",
                "user.email=acme-demo@example.com",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                message,
            ])
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date)
            .current_dir(cwd)
            .output()?;
        if out.status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "git commit in {}: {}",
                cwd.display(),
                String::from_utf8_lossy(&out.stderr).trim()
            )))
        }
    }

    /// `git <args>` in `cwd`: its stdout on exit 0.
    fn git_out(cwd: &Path, args: &[&str]) -> Option<String> {
        std::process::Command::new("git")
            .args(args)
            .current_dir(cwd)
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Makes `folder` a git worktree of the clone `cwd` on the branch `worktree-<name>` (from
    /// the clone's `HEAD`; the branch taken as it is when it exists), as the real `--worktree`
    /// does in a git repository: the engine's push and checks read it (P1 Tasks 9, 10). A clone
    /// that is no repository (most tests' `.git/config` alone) gets a plain folder.
    fn git_worktree(cwd: &Path, folder: &Path, name: &str) {
        let branch = format!("worktree-{name}");
        let path = folder.to_string_lossy().into_owned();
        let add = |args: &[&str]| {
            std::process::Command::new("git")
                .args(args)
                .current_dir(cwd)
                .output()
                .is_ok_and(|out| out.status.success())
        };
        if !add(&["worktree", "add", "-q", "-b", &branch, &path]) {
            add(&["worktree", "add", "-q", &path, &branch]);
        }
    }

    /// Whether `worktree` holds nothing `rm` keeps (see [`rm`]); one that is gone is clean.
    fn clean(worktree: &Path) -> bool {
        if worktree.join(".git").exists() {
            return std::process::Command::new("git")
                .args(["status", "--porcelain", "--untracked-files=all"])
                .current_dir(worktree)
                .output()
                .is_ok_and(|out| out.status.success() && out.stdout.is_empty());
        }
        fs::read_dir(worktree).map_or(true, |mut entries| entries.next().is_none())
    }

    /// Removes the clean `worktree`: a git worktree with `git worktree remove` and `git branch
    /// -D worktree-<name>` in its clone (`<clone>/.claude/worktrees/<name>`), a plain folder
    /// as a folder.
    fn remove_worktree(worktree: &Path) {
        let clone = worktree.ancestors().nth(3);
        let name = worktree
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        if let (true, Some(clone), Some(name)) = (worktree.join(".git").exists(), clone, name) {
            let git = |args: &[&str]| {
                let _ = std::process::Command::new("git")
                    .args(args)
                    .current_dir(clone)
                    .output();
            };
            git(&["worktree", "remove", "--force", &worktree.to_string_lossy()]);
            git(&["branch", "-D", &format!("worktree-{name}")]);
        } else {
            let _ = fs::remove_dir_all(worktree);
        }
    }

    /// What a played turn leaves the session waiting on until the next turn: a `tool_use`
    /// with no `tool_result` (its id), the row `waiting`/`blocked`/"input needed", or, when
    /// `quiet` (a `blocked: true` turn, the Mac's row of Task 1's claim 1), `idle`/`blocked`
    /// with no `waitingFor`: only the pending call tells it from an ended turn. A `needs`
    /// turn (user-flow P2 Task 6, fact F8) holds no `tool_use` (`call` none): its row waits
    /// `waiting`/`blocked`/"permission prompt" and only its job state names the call.
    struct Held {
        call: Option<String>,
        quiet: bool,
    }

    /// The job state of the row `id` (F8): `<config>/jobs/<id>/state.json`.
    fn job_state(config: &Path, id: &Value) -> PathBuf {
        config
            .join("jobs")
            .join(id.as_str().unwrap_or_default())
            .join("state.json")
    }

    /// The call a `blocked: true` turn holds when it names no `pending` one.
    fn quiet_call() -> Value {
        json!({"tool": "Bash", "input": {"command": "true"}})
    }

    /// What `turn` leaves the session held on: a `needs` turn writes its job state (no
    /// `tool_use`); a `pending` or `blocked: true` turn adds a `tool_use` with the id `call` to
    /// `content`; any other holds nothing.
    fn holds(
        turn: &Value,
        (config, id, live): (&Path, &Value, &Value),
        call: &str,
        content: &mut Vec<Value>,
    ) -> io::Result<Option<Held>> {
        if let Some(needs) = turn["needs"].as_str() {
            write_needs(config, id, live, needs)?;
            return Ok(Some(Held {
                call: None,
                quiet: false,
            }));
        }
        let quiet = turn["blocked"] == true;
        let pending = turn
            .get("pending")
            .filter(|pending| pending.is_object())
            .cloned()
            .or_else(|| quiet.then(quiet_call));
        Ok(pending.map(|pending| {
            content.push(json!({
                "type": "tool_use", "id": call,
                "name": pending["tool"], "input": pending["input"],
            }));
            Held {
                call: Some(call.to_owned()),
                quiet,
            }
        }))
    }

    /// Answers what the turn before left `held`: its `tool_use` gets a `tool_result`; a call
    /// the job state named is answered by removing that state.
    fn answer(
        transcript: &mut Transcript,
        config: &Path,
        id: &Value,
        held: Option<Held>,
    ) -> io::Result<()> {
        match held {
            Some(Held {
                call: Some(call), ..
            }) => transcript.tool_result(&call, "done", false),
            Some(Held { call: None, .. }) => {
                let _ = fs::remove_file(job_state(config, id));
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// Writes the job state of the row `id` (F8): `{cwd, needs}`, no `needs` when it is empty.
    /// The transcript holds no `tool_use` for it: only the job state names the call.
    fn write_needs(config: &Path, id: &Value, live: &Value, needs: &str) -> io::Result<()> {
        let state = job_state(config, id);
        if let Some(folder) = state.parent() {
            fs::create_dir_all(folder)?;
        }
        let body = if needs.is_empty() {
            json!({"cwd": live})
        } else {
            json!({"cwd": live, "needs": needs})
        };
        fs::write(&state, body.to_string())
    }

    /// The fake Worker: plays `spec`'s turns into the transcript and keeps its row.
    fn play(config: &Path, spec: &Value) -> io::Result<()> {
        let began = Instant::now();
        let me = std::process::id();
        let mut pids = OpenOptions::new()
            .create(true)
            .append(true)
            .open(config.join(workers::PIDS))?;
        pids.write_all(format!("{me}\n").as_bytes())?;
        drop(pids);
        let id = spec["id"].clone();
        let live = spec["live"].clone();
        if spec["insert"].is_object() {
            std::thread::sleep(LATE_ROW);
            let mut row = spec["insert"].clone();
            row["pid"] = json!(me);
            row["cwd"] = live.clone();
            insert(config, row).map_err(io::Error::other)?;
        } else {
            set(config, &id, |row| {
                row["pid"] = json!(me);
                row["cwd"] = live.clone();
            })?;
        }
        if spec["fillSession"] == true {
            std::thread::sleep(SLOW_ROW);
            let session = spec["sessionId"].clone();
            set(config, &id, |row| row["sessionId"] = session.clone())?;
        }
        let mut transcript = Transcript::open(
            PathBuf::from(spec["transcript"].as_str().unwrap_or_default()),
            spec["sessionId"].as_str().unwrap_or_default(),
            live.clone(),
        )?;
        for call in transcript.open_calls() {
            transcript.tool_result(&call, INTERRUPTED, true)?;
        }
        transcript.prompt(spec["prompt"].as_str().unwrap_or_default())?;
        let mut held: Option<Held> = None;
        let turns = spec["turns"].as_array().cloned().unwrap_or_default();
        for (at, turn) in turns.iter().enumerate() {
            if held.is_none() {
                set(config, &id, |row| {
                    words(row, "busy", "working", None);
                    row["_ended"] = json!(false);
                })?;
            }
            std::thread::sleep(Duration::from_millis(turn["delayMs"].as_u64().unwrap_or(0)));
            answer(&mut transcript, config, &id, held.take())?;
            transcript.api_request()?;
            let folder = PathBuf::from(live.as_str().unwrap_or_default());
            if let Some(message) = turn["commit"].as_str() {
                commit_empty(&folder, message)?;
            }
            let text = turn["text"].as_str().unwrap_or_default();
            let text = if text.contains(HEAD_MARK) {
                let sha = git_out(&folder, &["rev-parse", "--short=7", "HEAD"])
                    .ok_or_else(|| io::Error::other("{head}: the folder has no HEAD"))?;
                text.replace(HEAD_MARK, sha.trim())
            } else {
                text.to_owned()
            };
            let text = worker_commit(&folder, &text)?;
            let text = text.as_str();
            let mut content = vec![
                json!({"type": "thinking", "thinking": "The fake thinks.", "signature": "fake"}),
                json!({"type": "text", "text": text}),
            ];
            held = holds(
                turn,
                (config, &id, &live),
                &format!("toolu_fake_{me}_{at}"),
                &mut content,
            )?;
            transcript.assistant(&content)?;
            match &held {
                Some(held) => {
                    let (status, word) = match held {
                        Held { call: None, .. } => ("waiting", Some("permission prompt")),
                        Held { quiet: true, .. } => ("idle", None),
                        Held { .. } => ("waiting", Some("input needed")),
                    };
                    set(config, &id, |row| words(row, status, "blocked", word))?;
                }
                // An ended turn, as claude 2.1.318 shows it: `blocked`, `idle`, no word; a
                // `settled` one as the 2B try saw it too: `working`, `idle`, after a
                // `turn_duration` line.
                None if turn["settled"] == true => {
                    transcript.turn_duration()?;
                    set(config, &id, |row| {
                        words(row, "idle", "working", None);
                        row["_ended"] = json!(true);
                    })?;
                }
                None => set(config, &id, |row| {
                    words(row, "idle", "blocked", None);
                    row["_ended"] = json!(true);
                })?,
            }
        }
        // A live session: it waits for `stop`.
        while began.elapsed() < LIFETIME {
            std::thread::sleep(Duration::from_secs(1));
        }
        Ok(())
    }

    /// The row's words; `waitingFor` is in the row only when there is a word (claim 5).
    fn words(row: &mut Value, status: &str, state: &str, waiting_for: Option<&str>) {
        row["status"] = json!(status);
        row["state"] = json!(state);
        match waiting_for {
            Some(word) => row["waitingFor"] = json!(word),
            None => {
                if let Some(fields) = row.as_object_mut() {
                    fields.remove("waitingFor");
                }
            }
        }
    }

    /// Changes the row `id`, when the list still has it.
    fn set(config: &Path, id: &Value, change: impl FnOnce(&mut Value)) -> io::Result<()> {
        workers::update_rows(config, |rows| {
            if let Some(row) = rows.iter_mut().find(|row| &row["id"] == id) {
                change(row);
            }
        })
    }

    fn insert(config: &Path, row: Value) -> Result<(), String> {
        workers::update_rows(config, |rows| rows.push(row)).map_err(|error| error.to_string())
    }

    /// A new row, as the real tool shows it right after a start: `cwd` the clone, no pid.
    fn row(id: &str, session: &str, name: &str, home: &Path, live: &Path, worktree: bool) -> Value {
        json!({
            "cwd": home, "id": id, "kind": "background", "name": name, "pid": null,
            "sessionId": session, "startedAt": now_ms(), "state": "working", "status": "busy",
            "_home": home, "_live": live,
            "_worktree": if worktree { json!(live) } else { Value::Null },
        })
    }

    /// Starts the fake Worker for `spec` in `live`, detached: its own session, no stdio
    /// shared with this call (as `claude` hands a session to its daemon); its pid.
    fn spawn(spec: &Value, live: &Path) -> Result<u32, String> {
        let exe = std::env::current_exe().map_err(|error| format!("current_exe: {error}"))?;
        let mut command = Command::new(exe);
        command
            .arg("__play")
            .arg(spec.to_string())
            .current_dir(live)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: the closure runs in the forked child before `exec`; `setsid` is
        // async-signal-safe, allocates nothing and touches no state shared with the parent.
        unsafe {
            command.pre_exec(|| rustix::process::setsid().map(drop).map_err(io::Error::from));
        }
        let child = command
            .spawn()
            .map_err(|error| format!("the fake Worker did not start: {error}"))?;
        // Recorded before this call returns, so a test that kills at once never misses it
        // (the Worker writes its own line too, as its first act).
        let config = std::env::var_os("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .unwrap_or_default();
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(config.join(workers::PIDS))
            .and_then(|mut pids| pids.write_all(format!("{}\n", child.id()).as_bytes()))
            .map_err(|error| format!("{}: {error}", workers::PIDS))?;
        Ok(child.id())
    }

    /// `--bg`'s stdout: `backgrounded · <id> · <name>` (a copy without `--name`:
    /// `backgrounded · <id>`), then the hint lines.
    fn backgrounded(id: &str, name: Option<&str>) -> String {
        let mut out = match name {
            Some(name) => format!("backgrounded · {id} · {name}\n"),
            None => format!("backgrounded · {id}\n"),
        };
        for hint in HINTS {
            out.push_str(hint);
            out.push('\n');
        }
        out
    }

    /// A name made from the prompt's first line, as the real tool names a session started
    /// without `--name`.
    fn name_of(prompt: &str) -> String {
        let line = prompt
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("background session");
        line.chars().take(60).collect()
    }

    /// The fixture of Worker `name`: `$FAKE_CLAUDE_FIXTURES/workers/<name>.json`, else one
    /// turn "DONE: <the prompt's first line>".
    fn fixture(name: &str, prompt: &str) -> Result<Value, String> {
        let plain = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
        let found = std::env::var_os("FAKE_CLAUDE_FIXTURES")
            .filter(|_| plain)
            .map(|dir| Path::new(&dir).join("workers").join(format!("{name}.json")))
            .and_then(|path| match fs::read_to_string(&path) {
                Ok(text) => Some(
                    serde_json::from_str::<Value>(&text)
                        .map_err(|error| format!("{}: {error}", path.display())),
                ),
                Err(_) => None,
            });
        match found {
            Some(parsed) => parsed,
            None => Ok(json!({
                "turns": [{"delayMs": 200, "text": format!("DONE: {}", first_line(prompt))}]
            })),
        }
    }

    /// What the k-th `--bg` start of Worker `name` plays (k from 0): with a `starts: [..]` list,
    /// its k-th entry's keys over the fixture's (the last entry again after that), else the
    /// fixture. The count is kept in `<config>/fake-starts/<name>`, one per start; a resume
    /// reads the fixture's own `onResume` and `replies`.
    fn start_fixture(config: &Path, name: &str, fixture: Value) -> Result<Value, String> {
        let Some(starts) = fixture.get("starts").and_then(Value::as_array).cloned() else {
            return Ok(fixture);
        };
        let folder = config.join("fake-starts");
        fs::create_dir_all(&folder).map_err(|error| format!("fake-starts: {error}"))?;
        let counter = folder.join(name);
        let k: usize = fs::read_to_string(&counter)
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .unwrap_or(0);
        fs::write(&counter, (k + 1).to_string())
            .map_err(|error| format!("fake-starts: {error}"))?;
        let Some(entry) = starts.get(k).or(starts.last()).and_then(Value::as_object) else {
            return Ok(fixture);
        };
        let mut merged = fixture;
        if let Some(object) = merged.as_object_mut() {
            object.remove("starts");
            for (key, value) in entry {
                object.insert(key.clone(), value.clone());
            }
        }
        Ok(merged)
    }

    /// The turns a resume of Worker `name` plays: the turns of its fixture's `replies` entry
    /// with the longest `startsWith` the stdin's first non-empty line starts with (so `qa:
    /// pass` wins over `qa:` in any order), else its `onResume`, else one turn "continued:
    /// <stdin's first line>".
    fn on_resume(name: &str, prompt: &str) -> Result<Value, String> {
        let fixture = fixture(name, prompt)?;
        let first = first_line(prompt);
        let reply = fixture
            .get("replies")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|reply| {
                let prefix = reply["startsWith"].as_str()?;
                first.starts_with(prefix).then_some((prefix.len(), reply))
            })
            .max_by_key(|(length, _)| *length)
            .map(|(_, reply)| reply["turns"].clone());
        Ok(match reply.or_else(|| fixture.get("onResume").cloned()) {
            Some(turns) if turns.is_array() => turns,
            _ => json!([{"delayMs": 200, "text": format!("continued: {first}")}]),
        })
    }

    /// The first non-empty line of `text`, trimmed, as [`name_of`] reads it.
    fn first_line(text: &str) -> &str {
        text.lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or_default()
    }

    /// A new UUID (v4 form): a sessionId, an entry's `uuid`.
    fn new_uuid() -> String {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_nanos()),
        );
        hasher.write_u32(std::process::id());
        let high = hasher.finish();
        hasher.write_u64(high);
        let low = hasher.finish();
        let hex = format!("{high:016x}{low:016x}");
        format!(
            "{}-{}-4{}-a{}-{}",
            &hex[0..8],
            &hex[8..12],
            &hex[13..16],
            &hex[17..20],
            &hex[20..32]
        )
    }

    /// A session's id: `fake-` and the sessionId's first 8 hex digits, so a resume of a gone
    /// row gets its id again (claim 14).
    fn id_of(session: &str) -> String {
        format!("fake-{}", session.chars().take(8).collect::<String>())
    }

    /// The real tool's `timestamp`: ISO-8601 UTC with milliseconds,
    /// `2026-11-02T13:22:01.220Z`.
    fn iso_now() -> String {
        let ms = now_ms();
        let (days, rest) = (ms / 86_400_000, ms % 86_400_000);
        let (hour, minute, second, milli) = (
            rest / 3_600_000,
            rest / 60_000 % 60,
            rest / 1000 % 60,
            rest % 1000,
        );
        // Howard Hinnant's `civil_from_days`, for days since 1970-01-01 (always after it).
        let z = days + 719_468;
        let era = z / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + u64::from(month <= 2);
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{milli:03}Z")
    }

    /// One session's transcript, written as the real tool writes it (2.1.317's files read
    /// for their structure): a new file starts with lines that hold no `message` (`mode`,
    /// `permission-mode`); every `user` and `assistant` entry carries `parentUuid`, `uuid`,
    /// `timestamp` (ISO-8601), `version`, `sessionId`, `cwd`, `isSidechain`, `userType` and
    /// `entrypoint`; the prompt is a `user` entry with string `content`; a `tool_result`
    /// carries `is_error`; an `api-request-blob` (a `message` of system text, neither `user`
    /// nor `assistant`) comes before each assistant turn.
    struct Transcript {
        path: PathBuf,
        session: String,
        cwd: Value,
        /// The `uuid` of the last entry: the next one's `parentUuid`.
        parent: Option<String>,
    }

    impl Transcript {
        fn open(path: PathBuf, session: &str, cwd: Value) -> io::Result<Self> {
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder)?;
            }
            let existing = fs::read_to_string(&path).ok();
            let parent = existing.as_deref().and_then(|text| {
                text.lines()
                    .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                    .filter_map(|entry| entry["uuid"].as_str().map(str::to_owned))
                    .next_back()
            });
            let transcript = Self {
                path,
                session: session.to_owned(),
                cwd,
                parent,
            };
            if existing.is_none() {
                transcript.line(&json!({
                    "type": "mode", "mode": "normal", "sessionId": session,
                }))?;
                transcript.line(&json!({
                    "type": "permission-mode", "permissionMode": "auto", "sessionId": session,
                }))?;
            }
            Ok(transcript)
        }

        fn line(&self, entry: &Value) -> io::Result<()> {
            append(&self.path, entry).map_err(io::Error::other)
        }

        /// Appends a `user` or `assistant` entry with the fields every such entry carries.
        fn entry(&mut self, kind: &str, message: &Value) -> io::Result<()> {
            let uuid = new_uuid();
            self.line(&json!({
                "parentUuid": self.parent, "isSidechain": false, "type": kind,
                "message": message, "uuid": uuid, "timestamp": iso_now(),
                "userType": "external", "entrypoint": "cli", "cwd": self.cwd,
                "sessionId": self.session, "version": VERSION,
            }))?;
            self.parent = Some(uuid);
            Ok(())
        }

        fn prompt(&mut self, text: &str) -> io::Result<()> {
            self.entry("user", &json!({"role": "user", "content": text}))
        }

        fn tool_result(&mut self, call: &str, text: &str, is_error: bool) -> io::Result<()> {
            self.entry(
                "user",
                &json!({"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": call, "content": text,
                     "is_error": is_error}
                ]}),
            )
        }

        /// One assistant message, as the real tool writes it: each content block its own
        /// entry, all under the message's id; the last one carries the `stop_reason`
        /// (`tool_use` when it is a call, else `end_turn`), the others none. Each entry carries
        /// the message's same `usage` ([`USAGE`], 1 000 tokens a message), as the real tool's do
        /// (issue #96).
        fn assistant(&mut self, content: &[Value]) -> io::Result<()> {
            let message = format!("msg_fake_{}", new_uuid().replace('-', ""));
            let usage: Value = serde_json::from_str(USAGE).map_err(io::Error::other)?;
            for (at, block) in content.iter().enumerate() {
                let stop = if at + 1 < content.len() {
                    Value::Null
                } else if block["type"] == "tool_use" {
                    json!("tool_use")
                } else {
                    json!("end_turn")
                };
                self.entry(
                    "assistant",
                    &json!({
                        "id": message, "type": "message", "role": "assistant",
                        "model": "claude-fake", "content": [block], "stop_reason": stop,
                        "usage": usage,
                    }),
                )?;
            }
            Ok(())
        }

        /// The line the real tool writes after an ended turn (2.1.318, the 2B try): a
        /// `system` entry with no `message`, which the result reader skips.
        fn turn_duration(&self) -> io::Result<()> {
            self.line(&json!({
                "type": "system", "subtype": "turn_duration", "durationMs": 1000,
                "sessionId": self.session, "uuid": new_uuid(),
            }))
        }

        /// The request the real tool logs before an assistant turn: system text in a
        /// `message`, under a type the result reader must skip.
        fn api_request(&self) -> io::Result<()> {
            self.line(&json!({
                "type": "api-request-blob", "hash": new_uuid(), "sessionId": self.session,
                "message": {"role": "user", "content": [
                    {"type": "text", "text": "<system-reminder>the fake's request</system-reminder>"}
                ]},
            }))
        }

        /// The `tool_use` ids the main thread opened and never answered.
        fn open_calls(&self) -> Vec<String> {
            let text = fs::read_to_string(&self.path).unwrap_or_default();
            let mut open: Vec<String> = Vec::new();
            for entry in text
                .lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .filter(|entry| matches!(entry["type"].as_str(), Some("user" | "assistant")))
            {
                for block in entry["message"]["content"].as_array().into_iter().flatten() {
                    match block["type"].as_str() {
                        Some("tool_use") => open.extend(block["id"].as_str().map(str::to_owned)),
                        Some("tool_result") => {
                            open.retain(|call| block["tool_use_id"].as_str() != Some(call));
                        }
                        _ => {}
                    }
                }
            }
            open
        }
    }
}

/// Another OS: no fake Worker (the detach is Unix's `setsid`).
#[cfg(not(unix))]
mod worker_forms {
    use std::process::ExitCode;

    pub fn is_worker_form(args: &[String]) -> bool {
        matches!(
            args.first().map(String::as_str),
            Some("agents" | "stop" | "rm" | "__play")
        ) || args.iter().any(|arg| arg == "--bg")
    }

    pub fn run(_args: &[String]) -> Result<ExitCode, String> {
        Err("the Worker forms are not on this OS".to_owned())
    }
}

/// `claude auth status --json` and `claude auth login --claudeai`, as C1 found them (2.1.332),
/// with their state in `$CLAUDE_CONFIG_DIR`:
///
/// - [`SIGNED_OUT`] there: `status` prints `{"loggedIn": false}` and exits 1; else
///   [`SIGNED_IN`] there: `status` prints `loggedIn: true` with the account in `email`; else
///   the plain logged-in status (no account), as before P5;
/// - `login` writes its pid to [`LOGIN_PID`], prints "Opening browser to sign in…", "If the
///   browser didn't open, visit:", an OSC-8 link to `https://claude.ai/oauth/authorize?…`
///   whose `state` is per sign-in, then "Paste code here if prompted > " with no newline, and
///   waits for one line on stdin. A line `<code>#<state>` of its own state signs it in as
///   `$FAKE_CLAUDE_EMAIL` (default [`EMAIL`]): "Login successful.", exit 0. Another line, or
///   the end of stdin, fails it with a line on stderr, exit 1.
mod auth {
    use std::io::{BufRead as _, Write as _};
    use std::path::PathBuf;
    use std::process::ExitCode;

    /// The file whose presence signs the fake out.
    pub const SIGNED_OUT: &str = "fake-signed-out";
    /// The file a sign-in writes: the account's email.
    pub const SIGNED_IN: &str = "fake-signed-in";
    /// The file a sign-in writes its pid to.
    pub const LOGIN_PID: &str = "fake-login.pid";
    /// The account a sign-in signs in as by default.
    pub const EMAIL: &str = "tester@example.com";

    fn config() -> Option<PathBuf> {
        std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from)
    }

    pub fn status() -> ExitCode {
        let config = config();
        if config
            .as_ref()
            .is_some_and(|dir| dir.join(SIGNED_OUT).exists())
        {
            println!(r#"{{"loggedIn":false,"authMethod":"none"}}"#);
            return ExitCode::from(1);
        }
        let email = config.and_then(|dir| std::fs::read_to_string(dir.join(SIGNED_IN)).ok());
        match email {
            Some(email) => println!(
                "{}",
                serde_json::json!({"loggedIn": true, "authMethod": "claude.ai",
                    "email": email.trim()})
            ),
            None => println!(r#"{{"loggedIn":true,"authMethod":"fake"}}"#),
        }
        ExitCode::SUCCESS
    }

    pub fn login(args: &[String]) -> Result<ExitCode, String> {
        if args != ["auth", "login", "--claudeai"] {
            return Err(format!("not the sign-in the engine runs: {args:?}"));
        }
        let config = config().ok_or("CLAUDE_CONFIG_DIR is not set")?;
        let pid = std::process::id();
        std::fs::write(config.join(LOGIN_PID), pid.to_string()).map_err(|e| e.to_string())?;
        let state = format!("fakestate{pid}");
        let url = format!(
            "https://claude.ai/oauth/authorize?code=true&client_id=fake-client\
             &response_type=code&state={state}"
        );
        let mut out = std::io::stdout();
        let printed = write!(
            out,
            "Opening browser to sign in…\nIf the browser didn't open, visit:\n\
             \u{1b}]8;;{url}\u{7}{url}\u{1b}]8;;\u{7}\n\nPaste code here if prompted > "
        )
        .and_then(|()| out.flush());
        printed.map_err(|e| e.to_string())?;
        let mut line = String::new();
        let read = std::io::stdin()
            .lock()
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        if read == 0 {
            eprintln!("Login cancelled: no code was pasted.");
            return Ok(ExitCode::from(1));
        }
        match line.trim().split_once('#') {
            Some((code, pasted)) if !code.is_empty() && pasted == state => {
                let email = std::env::var("FAKE_CLAUDE_EMAIL").unwrap_or_else(|_| EMAIL.to_owned());
                std::fs::write(config.join(SIGNED_IN), email).map_err(|e| e.to_string())?;
                let _ = std::fs::remove_file(config.join(SIGNED_OUT));
                println!("\nLogin successful.");
                Ok(ExitCode::SUCCESS)
            }
            _ => {
                eprintln!("OAuth error: Invalid code. Please make sure the full code was copied.");
                Ok(ExitCode::from(1))
            }
        }
    }
}

/// A QA card's automated QA run (issue #67): a prompt whose first line is "Run the automated QA
/// for GitHub issue #<n> in <repo>: …" answers from `$FAKE_CLAUDE_FIXTURES/qa-run/<owner>-<name>-
/// <n>.json` when it is there: `{mode?, tests?: {"<id>": {verdict?, evidence?}}, delayMs?}`. It
/// reads the tests' ids from the fenced data lines of the prompt and its work folder from the line
/// "Your work folder: <path>." By default each test `passed`, its evidence "The fake run saw
/// <title>.", and a screenshot `<id>.jpg` (a few bytes) written into the work folder; a fixture's
/// `tests` entry changes that test's verdict or evidence. The modes:
///
/// - `ok` (also with no file): as above;
/// - `no-shots`: no screenshot written, each `screenshot` null;
/// - `bad`: every verdict `maybe`, which the engine refuses;
/// - `error`: `is_error: true`, no `structured_output`, exit 1;
/// - `budget`: a rating's `budget` stop.
///
/// The call is logged as a rating is, and its stream is a rating's.
mod qa_run {
    use std::fs;
    use std::path::Path;
    use std::process::ExitCode;
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::{
        append, entry, fixture_in, now_ms, print_budget_stop, print_prelude, print_stream,
        rate_limit_event,
    };

    /// The bytes of a fake screenshot.
    pub const SHOT: &[u8] = b"\xff\xd8fake-jpeg\xff\xd9";

    /// One run for `<repo>#<n>`.
    pub fn run(args: &[String], prompt: &str, n: &str, repo: &str) -> Result<ExitCode, String> {
        let fixture = fixture_in("qa-run", repo, n)?;
        let log = std::env::var_os("FAKE_CLAUDE_LOG");
        if let Some(log) = &log {
            append(Path::new(log), &entry(args, prompt))?;
        }
        if let Some(delay) = fixture.get("delayMs").and_then(Value::as_u64) {
            std::thread::sleep(Duration::from_millis(delay));
        }
        let mode = fixture.get("mode").and_then(Value::as_str).unwrap_or("ok");
        print_prelude(args, rate_limit_event(&fixture).as_ref());
        let answered = match mode {
            "ok" | "no-shots" | "bad" => {
                let folder = folder_of(prompt).ok_or("no work folder in the prompt")?;
                let tests = tests_of(prompt)
                    .into_iter()
                    .map(|test| answer(&test, &fixture, mode, folder))
                    .collect::<Result<Vec<_>, String>>()?;
                Ok(print_answer(&json!({ "tests": tests })))
            }
            "error" => {
                let failed = json!({
                    "type": "result", "subtype": "error_during_execution", "is_error": true,
                    "result": "the fake run failed", "session_id": "fake",
                    "total_cost_usd": 0.0, "permission_denials": []
                });
                print_stream(&failed.to_string());
                Ok(ExitCode::FAILURE)
            }
            "budget" => Ok(print_budget_stop()),
            other => Err(format!(
                "qa-run/{}-{n}.json: unknown mode {other:?}",
                repo.replace('/', "-")
            )),
        };
        if let Some(log) = &log {
            append(
                Path::new(log),
                &json!({"pid": std::process::id(), "end": now_ms()}),
            )?;
        }
        answered
    }

    /// The work folder the prompt names: "Your work folder: <path>.".
    fn folder_of(prompt: &str) -> Option<&str> {
        prompt
            .lines()
            .find_map(|line| line.strip_prefix("Your work folder: "))
            .and_then(|rest| {
                rest.split_once(". ")
                    .map_or(Some(rest), |(path, _)| Some(path))
            })
            .map(|path| path.trim_end_matches('.'))
    }

    /// The tests of the prompt's data fence, one JSON object per line.
    fn tests_of(prompt: &str) -> Vec<Value> {
        let mut inside = false;
        let mut tests = Vec::new();
        for line in prompt.lines() {
            if line.starts_with("<data id=") {
                inside = true;
            } else if line.starts_with("</data id=") {
                inside = false;
            } else if inside && let Ok(test) = serde_json::from_str::<Value>(line) {
                tests.push(test);
            }
        }
        tests
    }

    /// The answer to one test, its screenshot written into `folder` unless `no-shots`.
    fn answer(
        test: &Value,
        fixture: &serde_json::Map<String, Value>,
        mode: &str,
        folder: &str,
    ) -> Result<Value, String> {
        let id = test["id"].as_str().ok_or("a test with no id")?;
        let given = fixture.get("tests").and_then(|tests| tests.get(id));
        let verdict = match mode {
            "bad" => "maybe",
            _ => given
                .and_then(|test| test.get("verdict"))
                .and_then(Value::as_str)
                .unwrap_or("passed"),
        };
        let evidence = given
            .and_then(|test| test.get("evidence"))
            .and_then(Value::as_str)
            .map_or_else(
                || format!("The fake run saw {}.", test["title"].as_str().unwrap_or(id)),
                str::to_owned,
            );
        let screenshot = if mode == "no-shots" {
            Value::Null
        } else {
            let file = format!("{id}.jpg");
            fs::write(Path::new(folder).join(&file), SHOT)
                .map_err(|error| format!("{folder}/{file}: {error}"))?;
            json!(file)
        };
        Ok(json!({"id": id, "verdict": verdict, "evidence": evidence, "screenshot": screenshot}))
    }

    fn print_answer(output: &Value) -> ExitCode {
        let result = json!({
            "type": "result", "subtype": "success", "is_error": false,
            "result": "ran", "session_id": "fake",
            "total_cost_usd": 0.02,
            "usage": {"input_tokens": 10, "output_tokens": 5},
            "permission_denials": [],
            "structured_output": output
        });
        print_stream(&result.to_string());
        ExitCode::SUCCESS
    }
}

/// A review item's quick read (the Review desk, Task 9): a prompt whose first line is "Read this
/// pull request for a reviewer: <repo>#<n>. …" answers from
/// `$FAKE_CLAUDE_FIXTURES/quick-read/<owner>-<name>-<n>.json` when it is there: `{mode?,
/// answer?, delayMs?, windows?}`. The modes: `ok` (also with no file) `answer` as
/// `structured_output`, or with none the read `{"summary": "The fake read of <repo>#<n>.",
/// "risk": "low", "proposed": "comment", "draft": ""}`, exit 0; `error` an error result, exit 1;
/// `budget` a rating's `budget` stop. The call is logged as a rating is, its end too.
mod quick_read {
    use std::path::Path;
    use std::process::ExitCode;
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::{
        append, entry, fixture_in, now_ms, print_budget_stop, print_prelude, print_stream,
        rate_limit_event,
    };

    /// The quick read's first line, up to its PR.
    const LEAD: &str = "Read this pull request for a reviewer: ";

    /// `<n>` and `<repo>` of the prompt's first line, "Read this pull request for a reviewer:
    /// <repo>#<n>. …".
    pub fn pr_of(prompt: &str) -> Option<(String, String)> {
        let rest = prompt.lines().next()?.strip_prefix(LEAD)?;
        let named = rest.split_whitespace().next()?.trim_end_matches('.');
        let (repo, n) = named.rsplit_once('#')?;
        Some((n.to_owned(), repo.to_owned()))
    }

    /// One quick read of `<repo>#<n>`.
    pub fn answer(args: &[String], prompt: &str, n: &str, repo: &str) -> Result<ExitCode, String> {
        let fixture = fixture_in("quick-read", repo, n)?;
        let log = std::env::var_os("FAKE_CLAUDE_LOG");
        if let Some(log) = &log {
            append(Path::new(log), &entry(args, prompt))?;
        }
        print_prelude(args, rate_limit_event(&fixture).as_ref());
        if let Some(delay) = fixture.get("delayMs").and_then(Value::as_u64) {
            std::thread::sleep(Duration::from_millis(delay));
        }
        let read = fixture.get("answer").cloned().unwrap_or_else(|| {
            json!({"summary": format!("The fake read of {repo}#{n}."), "risk": "low",
                "proposed": "comment", "draft": ""})
        });
        let answered = match fixture.get("mode").and_then(Value::as_str).unwrap_or("ok") {
            "ok" => {
                let result = json!({
                    "type": "result", "subtype": "success", "is_error": false,
                    "result": "read", "session_id": "fake", "total_cost_usd": 0.04,
                    "usage": {"input_tokens": 50, "output_tokens": 10},
                    "permission_denials": [], "structured_output": read
                });
                print_stream(&result.to_string());
                Ok(ExitCode::SUCCESS)
            }
            "error" => {
                let failed = json!({
                    "type": "result", "subtype": "error_during_execution", "is_error": true,
                    "result": "the fake quick read failed", "session_id": "fake",
                    "total_cost_usd": 0.0, "permission_denials": []
                });
                print_stream(&failed.to_string());
                Ok(ExitCode::FAILURE)
            }
            "budget" => Ok(print_budget_stop()),
            other => Err(format!(
                "quick-read/{}-{n}.json: unknown mode {other:?}",
                repo.replace('/', "-")
            )),
        };
        if let Some(log) = &log {
            append(
                Path::new(log),
                &json!({"pid": std::process::id(), "end": now_ms()}),
            )?;
        }
        answered
    }
}
