//! `fake-installer --root <dir> --claude <program> --gh <file> [--fault <word>] [--port <n>]`:
//! the fake downloads of the two official installers for `e2e-app` (`testkit::installer`, whose
//! head gives the layout under the base). It builds its site in `<dir>`, and its first stdout
//! line is `listening <url>`, the base; it runs until killed. Each request is a line of
//! `<dir>/requests.log`.

use std::ffi::OsString;
use std::io::Write as _;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use testkit::installer::{FakeInstaller, Fault, SiteSpec};

const USAGE: &str = "usage: fake-installer --root <dir> --claude <program> --gh <file> [--fault none|bad-sum|no-sums|no-line|lookalike-line|reads-stdin] [--port <n>]";

fn main() -> ExitCode {
    let (spec, port) = match parse(std::env::args_os().skip(1)) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("fake-installer: {message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let fake = match FakeInstaller::bind(&spec, SocketAddr::from(([127, 0, 0, 1], port))) {
        Ok(fake) => fake,
        Err(error) => {
            eprintln!("fake-installer: {error}");
            return ExitCode::FAILURE;
        }
    };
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

fn parse(mut args: impl Iterator<Item = OsString>) -> Result<(SiteSpec, u16), String> {
    let (mut root, mut claude, mut gh) = (None, None, None);
    let mut fault = Fault::None;
    let mut port = 0;
    while let Some(arg) = args.next() {
        let flag = arg.to_str().map(str::to_owned);
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("{} needs a value", arg.display()))
        };
        match flag.as_deref() {
            Some("--root") => root = Some(PathBuf::from(value()?)),
            Some("--claude") => claude = Some(PathBuf::from(value()?)),
            Some("--gh") => gh = Some(PathBuf::from(value()?)),
            Some("--fault") => {
                let word = value()?;
                fault = word
                    .to_str()
                    .and_then(Fault::from_word)
                    .ok_or_else(|| format!("no fault {}", word.display()))?;
            }
            Some("--port") => {
                port = value()?
                    .to_str()
                    .and_then(|text| text.parse().ok())
                    .ok_or("--port takes a number")?;
            }
            _ => return Err(format!("unknown argument {}", arg.display())),
        }
    }
    let spec = SiteSpec {
        root: root.ok_or("--root is required")?,
        claude: claude.ok_or("--claude is required")?,
        gh: gh.ok_or("--gh is required")?,
        fault,
    };
    Ok((spec, port))
}
