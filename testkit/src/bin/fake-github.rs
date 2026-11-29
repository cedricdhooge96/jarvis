//! `fake-github --fixtures <dir> [--port <n>]`: the fake GitHub for `e2e-app`. Its first stdout
//! line is `listening <url>`; it runs until killed. `POST <url>/_fake/scenario` takes the
//! scenario controls as JSON (`testkit::github::Scenario`); `GET <url>/_fake/recorded` answers
//! `{operations, mutations}`: each request's `operationName` and the applied mutations' bodies.

use std::ffi::OsString;
use std::io::Write as _;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use testkit::github::FakeGithub;

const USAGE: &str = "usage: fake-github --fixtures <dir> [--port <n>]";

fn main() -> ExitCode {
    let (fixtures, port) = match parse(std::env::args_os().skip(1)) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("fake-github: {message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let fake = match FakeGithub::bind(SocketAddr::from(([127, 0, 0, 1], port))) {
        Ok(fake) => fake,
        Err(error) => {
            eprintln!("fake-github: cannot listen on port {port}: {error}");
            return ExitCode::FAILURE;
        }
    };
    match fake.serve_dir(&fixtures) {
        Ok(skipped) => {
            for path in skipped {
                eprintln!("fake-github: not served (no envelope): {}", path.display());
            }
        }
        Err(error) => {
            eprintln!("fake-github: {error}");
            return ExitCode::FAILURE;
        }
    }
    let mut stdout = std::io::stdout();
    if writeln!(stdout, "listening {}", fake.url())
        .and_then(|()| stdout.flush())
        .is_err()
    {
        return ExitCode::FAILURE;
    }
    loop {
        std::thread::park();
    }
}

fn parse(mut args: impl Iterator<Item = OsString>) -> Result<(PathBuf, u16), String> {
    let mut fixtures = None;
    let mut port = 0;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--fixtures") => {
                fixtures = Some(PathBuf::from(
                    args.next().ok_or("--fixtures takes a folder")?,
                ));
            }
            Some("--port") => {
                port = args
                    .next()
                    .and_then(|value| value.to_str()?.parse().ok())
                    .ok_or("--port takes a number from 0 to 65535")?;
            }
            _ => return Err(format!("unknown argument {}", arg.to_string_lossy())),
        }
    }
    Ok((fixtures.ok_or("--fixtures is required")?, port))
}
