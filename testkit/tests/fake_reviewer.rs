//! The fake command reviewer's forms: `--version`, and a review that reads its stdin and answers
//! as its fixture says (the findings printed as they are, a failure, nothing).
#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use tempfile::TempDir;

const FAKE: &str = env!("CARGO_BIN_EXE_fake-reviewer");

/// A folder with the fake linked as `codex`, and its fixtures folder.
fn site() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(FAKE, dir.path().join("codex")).unwrap();
    fs::create_dir_all(dir.path().join("fixtures")).unwrap();
    dir
}

/// Runs `codex args` with `stdin`, the site's fixtures and log.
fn codex(dir: &Path, args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(dir.join("codex"))
        .args(args)
        .current_dir(dir)
        .env("FAKE_REVIEWER_FIXTURES", dir.join("fixtures"))
        .env("FAKE_REVIEWER_LOG", dir.join("log"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn fixture(dir: &Path, text: &str) {
    fs::write(dir.join("fixtures/codex.json"), text).unwrap();
}

#[test]
fn the_version_names_the_program_it_runs_as() {
    let dir = site();
    let out = codex(dir.path(), &["--version"], "");
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "codex 1.0.0 (fake-reviewer)\n"
    );
}

#[test]
fn findings_are_printed_as_they_are_after_the_stdin_is_read_and_logged() {
    let dir = site();
    fixture(
        dir.path(),
        r#"{"mode": "findings", "findings": "BEGIN FINDINGS\nnone\nEND FINDINGS\n"}"#,
    );
    let out = codex(dir.path(), &["exec", "-"], "Review the change.\n");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "BEGIN FINDINGS\nnone\nEND FINDINGS\n"
    );
    let line: Value =
        serde_json::from_str(&fs::read_to_string(dir.path().join("log")).unwrap()).unwrap();
    assert_eq!(line["name"], "codex");
    assert_eq!(line["argv"], serde_json::json!(["exec", "-"]));
    assert_eq!(line["stdin"], "Review the change.\n");
}

#[test]
fn fail_exits_1_and_silent_prints_nothing() {
    let dir = site();
    fixture(dir.path(), r#"{"mode": "fail"}"#);
    let out = codex(dir.path(), &[], "x");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        "codex: the review failed\n"
    );
    fixture(dir.path(), r#"{"mode": "silent"}"#);
    let out = codex(dir.path(), &[], "x");
    assert_eq!(
        (out.status.code(), out.stdout.len(), out.stderr.len()),
        (Some(0), 0, 0)
    );
}

#[test]
fn no_fixture_exits_2() {
    let dir = site();
    let out = codex(dir.path(), &[], "x");
    assert_eq!(out.status.code(), Some(2), "{out:?}");
}
