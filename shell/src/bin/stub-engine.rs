//! A stand-in for `jarvis-engine serve`, for the supervisor's tests. It speaks just enough
//! protocol: it answers `hello` with a snapshot and then a reply, and echoes an `ok` reply
//! for every other request. Flags make it misbehave:
//!
//! - `--name NAME`: the snapshot's `engineVersion` is `NAME`, so a test can tell two launch
//!   specs apart;
//! - `--stderr N`: write `stderr line 1` to `stderr line N` at start;
//! - `--garbage`: print a line that is not JSON before anything else;
//! - `--commit`: treat every request after `hello` as a commit: write a snapshot at the next
//!   `rev`, then the reply at that `rev`, as the engine's writer orders them;
//! - `--exit CODE`: exit with `CODE` at start, after the stderr lines;
//! - `--hang`: never read stdin and never exit;
//! - `--exit-on-request CODE`: after `hello`, exit with `CODE` on the next request,
//!   without replying;
//! - `--frame-on-eof`: on stdin EOF, print one `notify` frame before exiting;
//! - `--eof-marker PATH`: on stdin EOF, create the file `PATH` before exiting;
//! - `--bad-stdout KIND`, `--bad-stderr KIND`: write one bad line first on that stream,
//!   where `KIND` is `overlong` (over the supervisor's cap for the stream) or `utf8`
//!   (not UTF-8).

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use jarvis_engine::domain::{GithubState, HudState, QuestionId};
use jarvis_engine::protocol::{Event, GatewayView, Reply, Request, SnapshotFrame};

#[derive(Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one field per command-line switch"
)]
struct Flags {
    name: String,
    stderr: u32,
    garbage: bool,
    commit: bool,
    exit: Option<u8>,
    hang: bool,
    exit_on_request: Option<u8>,
    frame_on_eof: bool,
    eof_marker: Option<PathBuf>,
    bad_stdout: Option<BadLine>,
    bad_stderr: Option<BadLine>,
}

#[derive(Clone, Copy)]
enum BadLine {
    Overlong,
    Utf8,
}

impl BadLine {
    fn parse(text: &str) -> Result<Self, String> {
        match text {
            "overlong" => Ok(Self::Overlong),
            "utf8" => Ok(Self::Utf8),
            other => Err(format!("unknown bad line {other}")),
        }
    }

    /// The line's bytes, newline included. `cap` is the supervisor's cap for the stream.
    fn bytes(self, cap: usize) -> Vec<u8> {
        let mut line = match self {
            Self::Overlong => vec![b'x'; cap + 16],
            Self::Utf8 => b"\xff\xfe is not UTF-8".to_vec(),
        };
        line.push(b'\n');
        line
    }
}

/// The supervisor's stdout line cap (32 MiB).
const STDOUT_CAP: usize = 32 * 1024 * 1024;

/// The supervisor's stderr line cap (64 KiB).
const STDERR_CAP: usize = 64 * 1024;

fn parse() -> Result<Flags, String> {
    let mut flags = Flags {
        name: "stub".to_owned(),
        ..Flags::default()
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--name" => flags.name = value()?,
            "--stderr" => flags.stderr = value()?.parse().map_err(|e| format!("{e}"))?,
            "--garbage" => flags.garbage = true,
            "--commit" => flags.commit = true,
            "--exit" => flags.exit = Some(value()?.parse().map_err(|e| format!("{e}"))?),
            "--hang" => flags.hang = true,
            "--exit-on-request" => {
                flags.exit_on_request = Some(value()?.parse().map_err(|e| format!("{e}"))?);
            }
            "--frame-on-eof" => flags.frame_on_eof = true,
            "--eof-marker" => flags.eof_marker = Some(PathBuf::from(value()?)),
            "--bad-stdout" => flags.bad_stdout = Some(BadLine::parse(&value()?)?),
            "--bad-stderr" => flags.bad_stderr = Some(BadLine::parse(&value()?)?),
            other => return Err(format!("unknown flag {other}")),
        }
    }
    Ok(flags)
}

fn write(event: &Event) -> io::Result<()> {
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, event)?;
    out.write_all(b"\n")?;
    out.flush()
}

fn reply(req: &str, rev: u64) -> Event {
    Event::Reply(Reply {
        req: Some(req.to_owned()),
        ok: true,
        rev,
        result: None,
        error: None,
    })
}

fn serve(flags: &Flags) -> io::Result<ExitCode> {
    if let Some(bad) = flags.bad_stdout {
        let mut out = io::stdout().lock();
        out.write_all(&bad.bytes(STDOUT_CAP))?;
        out.flush()?;
    }
    if let Some(bad) = flags.bad_stderr {
        io::stderr().lock().write_all(&bad.bytes(STDERR_CAP))?;
    }
    for line in 1..=flags.stderr {
        eprintln!("stderr line {line}");
    }
    if flags.garbage {
        println!("this line is not JSON");
    }
    if let Some(code) = flags.exit {
        return Ok(ExitCode::from(code));
    }
    if flags.hang {
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }
    let mut greeted = false;
    let mut rev = 1;
    let snapshot = |rev| {
        Event::Snapshot(Box::new(SnapshotFrame {
            rev,
            engine_version: flags.name.clone(),
            state: HudState::default(),
            inbox: Vec::new(),
            hosts: Vec::new(),
            first_launch: jarvis_engine::protocol::FirstLaunchView::default(),
            host_candidates: Vec::new(),
            ssh_aliases: Vec::new(),
            github: GithubState::Ok,
            gateway: GatewayView::default(),
            classes: jarvis_engine::protocol::ClassLabels::default(),
            flows: std::collections::BTreeMap::new(),
            my_defaults: jarvis_engine::domain::flow::my_defaults_view(
                &std::collections::BTreeMap::new(),
            ),
            repos: Vec::new(),
            strips: std::collections::BTreeMap::new(),
            item_views: std::collections::BTreeMap::new(),
            batch_views: std::collections::BTreeMap::new(),
            reports: std::collections::BTreeMap::new(),
            holds: Vec::new(),
            call_holds: Vec::new(),
            resources: Vec::new(),
        }))
    };
    for line in io::stdin().lock().lines() {
        let request: Request = serde_json::from_str(&line?).map_err(io::Error::other)?;
        if greeted && let Some(code) = flags.exit_on_request {
            return Ok(ExitCode::from(code));
        }
        if matches!(request, Request::Hello { .. }) {
            greeted = true;
            write(&snapshot(rev))?;
        } else if flags.commit {
            rev += 1;
            write(&snapshot(rev))?;
        }
        write(&reply(request.req(), rev))?;
    }
    if flags.frame_on_eof {
        write(&Event::Notify {
            question: QuestionId::new("stub-after-eof").map_err(io::Error::other)?,
            title: "written after stdin closed".to_owned(),
        })?;
    }
    if let Some(marker) = &flags.eof_marker {
        std::fs::write(marker, b"eof")?;
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let flags = match parse() {
        Ok(flags) => flags,
        Err(message) => {
            eprintln!("stub-engine: {message}");
            return ExitCode::from(2);
        }
    };
    serve(&flags).unwrap_or_else(|error| {
        eprintln!("stub-engine: {error}");
        ExitCode::from(1)
    })
}
