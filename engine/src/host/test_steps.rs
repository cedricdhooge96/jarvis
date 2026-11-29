//! `host.test`: a supervisor's connect and reads once, on a throwaway connection, as the ordered
//! steps Settings shows (spec §4.7). The connect takes the launcher's `hello` timeout, and the reads
//! the scan timeout, as a supervisor's do; an install keeps its own limits, so a slow first upload
//! does not fail the test that asked for it.

use super::client::last_reason;
use super::protocol::{Auth, Probe, ToolInfo};
use super::{
    HostClient, HostError, HostsOptions, Installed, launcher_of, logins_within, off_by,
    overrides_of,
};
use crate::domain::{HostKind, HostSettings, MAX_CLOCK_OFF, TestStep, TestStepName};
use crate::helper::clones::CloneScan;

/// Runs the test: the steps it came to, in order. It stops at the first of reach, platform or
/// helper that does not pass, as nothing after it can run. The steps after those read on whatever
/// each finds, so one test says all that is wrong.
pub(super) async fn run(
    kind: &HostKind,
    settings: &HostSettings,
    options: &HostsOptions,
) -> Vec<TestStep> {
    let mut steps = Vec::new();
    let readied = launcher_of(kind, options, false, &mut |step| steps.push(step)).await;
    let (launcher, installed) = match readied {
        Ok(readied) => readied,
        Err(error) => {
            stopped(&mut steps, &error);
            return steps;
        }
    };
    let client = match HostClient::connect_throwaway(&launcher).await {
        Ok(client) => client,
        Err(error) => {
            stopped(&mut steps, &error);
            return steps;
        }
    };
    let limit = options.scan_timeout;
    let read = read_steps(&client, installed, settings, options, &mut steps);
    if tokio::time::timeout(limit, read).await.is_err() {
        stopped(&mut steps, &HostError::Unanswered(limit));
    }
    steps
}

/// The steps of a connected helper, each as its read lands. A helper that does not answer its
/// probe is no helper a supervisor would keep.
async fn read_steps(
    client: &HostClient,
    installed: Installed,
    settings: &HostSettings,
    options: &HostsOptions,
    steps: &mut Vec<TestStep>,
) {
    let probe = match client.probe(&overrides_of(settings)).await {
        Ok(probe) => probe,
        Err(error) => {
            stopped(steps, &error);
            return;
        }
    };
    steps.push(helper_step(installed));
    steps.push(clock_step(&probe, options));
    steps.push(tool_step(TestStepName::Claude, probe.claude.as_ref()));
    steps.push(tool_step(TestStepName::Gh, probe.gh.as_ref()));
    let auth = logins_within(client, options.auth_timeout).await;
    steps.push(logins_step(auth.as_ref()));
    steps.push(clones_step(
        client.clones(&settings.clone_roots).await.as_ref(),
    ));
}

/// Adds the step the test stopped at: the first it does not hold yet. It failed, whichever it is: a
/// read that does not answer is no missing tool or login.
fn stopped(steps: &mut Vec<TestStep>, error: &HostError) {
    if let Some(next) = TestStepName::next_after(steps) {
        steps.push(TestStep::failed(next, why(error)));
    }
}

/// A step's words for `error`. A helper that is gone is named by its own last line on any exit, as
/// a non-POSIX shell's message must show (spec §4.2), where the host row keeps that for ssh's own
/// failure.
fn why(error: &HostError) -> String {
    match error {
        HostError::Gone {
            stderr_tail: Some(tail),
            ..
        } => last_reason(tail).map_or_else(|| error.to_string(), str::to_owned),
        // The row's word for it names a Rescan, and a test ignores the hold that waits for one.
        HostError::UploadDidNotAnswer => {
            "this build went up and did not run on this host".to_owned()
        }
        other => other.to_string(),
    }
}

fn helper_step(installed: Installed) -> TestStep {
    let version = env!("CARGO_PKG_VERSION");
    TestStep::passed(
        TestStepName::Helper,
        match installed {
            Installed::Kept => format!("jarvis-engine {version} answers"),
            Installed::Uploaded => format!("jarvis-engine {version} uploaded; it answers"),
        },
    )
}

fn clock_step(probe: &Probe, options: &HostsOptions) -> TestStep {
    if let Some(seconds) = off_by(probe, &*options.clock) {
        let off = HostError::ClockOff { seconds };
        return TestStep::failed(TestStepName::Clock, off.to_string());
    }
    TestStep::passed(
        TestStepName::Clock,
        if probe.now.is_some() {
            format!("within {MAX_CLOCK_OFF} s of this machine's")
        } else {
            "the helper names no clock".to_owned()
        },
    )
}

/// A tool step in boards 3.9's and 3.10's words (parity M2): the tool's name and its short
/// version ("GitHub CLI 2.98.0"); Settings' Details hold the path.
fn tool_step(name: TestStepName, tool: Option<&ToolInfo>) -> TestStep {
    let word = if name == TestStepName::Claude {
        "Claude Code"
    } else {
        "GitHub CLI"
    };
    let Some(tool) = tool else {
        return TestStep::warned(name, "not found on the machine's PATH");
    };
    match tool.version.as_deref().and_then(short_version) {
        Some(version) => TestStep::passed(name, format!("{word} {version}")),
        None => TestStep::passed(name, format!("{word} found")),
    }
}

/// The first dotted number of a version line: "gh version 2.98.0 (2026-08-20)" is "2.98.0".
fn short_version(line: &str) -> Option<&str> {
    line.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .find(|part| part.contains('.') && part.starts_with(|c: char| c.is_ascii_digit()))
        .map(|part| part.trim_end_matches('.'))
}

/// The sign-ins step in board 3.10's words (parity M2): "Claude Code and GitHub are signed in".
fn logins_step(auth: Result<&Auth, &HostError>) -> TestStep {
    let name = TestStepName::Logins;
    let auth = match auth {
        Ok(auth) => auth,
        Err(error) => return TestStep::failed(name, why(error)),
    };
    let as_login = auth
        .gh
        .login
        .as_ref()
        .map(|login| format!(" as @{login}"))
        .unwrap_or_default();
    let detail = match (auth.claude.logged_in, auth.gh.logged_in) {
        (true, true) if as_login.is_empty() => "Claude Code and GitHub are signed in".to_owned(),
        (true, true) => format!("Claude Code and GitHub are signed in, GitHub{as_login}"),
        (true, false) => "Claude Code is signed in; GitHub is not".to_owned(),
        (false, true) => format!("Claude Code is not signed in; GitHub is signed in{as_login}"),
        (false, false) => "Claude Code and GitHub are not signed in".to_owned(),
    };
    if auth.claude.logged_in && auth.gh.logged_in {
        TestStep::passed(name, detail)
    } else {
        TestStep::warned(name, detail)
    }
}

fn clones_step(scan: Result<&CloneScan, &HostError>) -> TestStep {
    let name = TestStepName::Clones;
    match scan.map(|scan| scan.clones.len()) {
        Ok(0) => TestStep::warned(name, "no clones found"),
        Ok(1) => TestStep::passed(name, "1 clone found"),
        Ok(count) => TestStep::passed(name, format!("{count} clones found")),
        Err(error) => TestStep::failed(name, why(error)),
    }
}
