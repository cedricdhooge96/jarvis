//! `fake-reviewer`: the stub of a command reviewer (`codex`, `gemini` or a typed command) in the
//! engine's tests and `e2e-app`. A test puts it on the command `PATH` under the name the
//! reviewer has (a link or a copy named `codex`), and names its answer in a fixture file.
//!
//! - `--version` prints `<name> 1.0.0 (fake-reviewer)`, `<name>` the file name it was run as,
//!   and exits 0.
//! - Any other call reads its whole stdin first (a reviewer reads its prompt to the end, so a
//!   caller that does not close the pipe makes it wait), then answers as the fixture
//!   `$FAKE_REVIEWER_FIXTURES/<name>.json` says: `{"mode": "findings", "findings": "<text>"}`
//!   prints the text as it is (the findings block; the fake does not know its format);
//!   `{"mode": "fail"}` prints `<name>: the review failed` on stderr and exits 1;
//!   `{"mode": "silent"}` prints nothing and exits 0. With no fixture it says so on stderr and
//!   exits 2.
//! - With `$FAKE_REVIEWER_LOG` set, each call but `--version` appends one JSON line before it
//!   answers: `{name, argv, cwd, stdin, env: {GIT_CONFIG_COUNT, GH_CONFIG_DIR, ghToken}}`
//!   (`argv` without the program; `env` what the session lock sets and unsets).

use std::ffi::OsStr;
use std::fs::OpenOptions;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde::Deserialize;
use serde_json::json;

/// What a fixture says the reviewer does.
#[derive(Debug, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
enum Fixture {
    /// Prints `findings` on stdout and exits 0.
    Findings {
        /// The text printed, as it is.
        findings: String,
    },
    /// A line on stderr and exit 1.
    Fail,
    /// Nothing printed, exit 0.
    Silent,
}

fn main() -> ExitCode {
    let mut words = std::env::args_os();
    let program = words.next().map(PathBuf::from).unwrap_or_default();
    let name = program
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or("fake-reviewer")
        .to_owned();
    let argv: Vec<String> = words
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    if argv.first().map(String::as_str) == Some("--version") {
        println!("{name} 1.0.0 (fake-reviewer)");
        return ExitCode::SUCCESS;
    }
    let mut stdin = Vec::new();
    if let Err(error) = std::io::stdin().read_to_end(&mut stdin) {
        eprintln!("{name}: stdin: {error}");
        return ExitCode::from(2);
    }
    if let Some(log) = std::env::var_os("FAKE_REVIEWER_LOG")
        && let Err(error) = append_log(Path::new(&log), &name, &argv, &stdin)
    {
        eprintln!("{name}: log: {error}");
        return ExitCode::from(2);
    }
    let fixture = match fixture_of(&name) {
        Ok(fixture) => fixture,
        Err(reason) => {
            eprintln!("{name}: {reason}");
            return ExitCode::from(2);
        }
    };
    match fixture {
        Fixture::Findings { findings } => {
            print!("{findings}");
            ExitCode::SUCCESS
        }
        Fixture::Fail => {
            eprintln!("{name}: the review failed");
            ExitCode::FAILURE
        }
        Fixture::Silent => ExitCode::SUCCESS,
    }
}

/// The fixture `$FAKE_REVIEWER_FIXTURES/<name>.json`.
fn fixture_of(name: &str) -> Result<Fixture, String> {
    let dir = std::env::var_os("FAKE_REVIEWER_FIXTURES")
        .ok_or_else(|| "no fixture: $FAKE_REVIEWER_FIXTURES is not set".to_owned())?;
    let path = Path::new(&dir).join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("no fixture at {}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

/// Appends the call's line to `log`.
fn append_log(log: &Path, name: &str, argv: &[String], stdin: &[u8]) -> std::io::Result<()> {
    let cwd = std::env::current_dir()?;
    let var = |name: &str| std::env::var(name).ok();
    let line = json!({
        "name": name,
        "argv": argv,
        "cwd": cwd,
        "stdin": String::from_utf8_lossy(stdin),
        "env": {
            "GIT_CONFIG_COUNT": var("GIT_CONFIG_COUNT"),
            "GH_CONFIG_DIR": var("GH_CONFIG_DIR"),
            "ghToken": std::env::var_os("GH_TOKEN").is_some(),
        },
    });
    let mut file = OpenOptions::new().create(true).append(true).open(log)?;
    writeln!(file, "{line}")
}
