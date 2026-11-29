//! The fake installer (user-flow P5), driven over plain HTTP/1.1 and run as a machine runs the
//! official installers: the `claude` script with `sh` and no stdin, the GitHub CLI's archive
//! unpacked and its checksum line checked with the system's `sha256sum -c`.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;
use testkit::installer::{
    FakeInstaller, Fault, GH_VERSION, HOME_LOG, SiteSpec, gh_archive, gh_checksums,
};

/// One HTTP answer, read whole (`Connection: close`).
struct Reply {
    status: u16,
    body: Vec<u8>,
}

impl Reply {
    fn text(&self) -> String {
        String::from_utf8(self.body.clone()).unwrap()
    }
}

/// `GET <url><path>`, its status and body.
fn get(url: &str, path: &str) -> Reply {
    let address = url.strip_prefix("http://").unwrap();
    let mut stream = TcpStream::connect(address).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line).unwrap();
    let status = status_line.split(' ').nth(1).unwrap().parse().unwrap();
    let mut length = None;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = Some(value.trim().parse::<usize>().unwrap());
        }
    }
    let mut body = Vec::new();
    match length {
        Some(length) => {
            body.resize(length, 0);
            reader.read_exact(&mut body).unwrap();
        }
        None => {
            reader.read_to_end(&mut body).unwrap();
        }
    }
    Reply { status, body }
}

/// A site in `dir` whose `claude` target and `gh` are two small scripts that say who they are.
fn spec(dir: &Path, fault: Fault) -> SiteSpec {
    let claude = dir.join("claude-target");
    std::fs::write(&claude, "#!/bin/sh\necho \"claude target ran: $*\"\n").unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    let gh = dir.join("gh-stub");
    std::fs::write(&gh, "#!/bin/sh\necho 'gh version 2.106.0 (fake)'\n").unwrap();
    SiteSpec {
        root: dir.join("site"),
        claude,
        gh,
        fault,
    }
}

fn start(dir: &Path, fault: Fault) -> FakeInstaller {
    FakeInstaller::start(&spec(dir, fault)).unwrap()
}

/// The archive name of this test machine's Linux CPU.
fn archive() -> String {
    gh_archive(
        "linux",
        if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "amd64"
        },
    )
}

/// The release download path of `name`, as `github.com` serves it.
fn download(name: &str) -> String {
    format!("/cli/cli/releases/download/v{GH_VERSION}/{name}")
}

/// Runs `script` with `sh`, `HOME` set to `home` and stdin `/dev/null`, as C4's recipe does.
fn run_script(script: &Path, home: &Path) -> std::process::Output {
    Command::new("sh")
        .arg(script)
        .env("HOME", home)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

/// Writes `reply`'s body into `dir/name`.
fn save(dir: &Path, name: &str, reply: &Reply) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, &reply.body).unwrap();
    path
}

/// `sha256sum -c -` in `dir`, fed `line`: whether the system's own check passes it.
fn sha256sum_passes(dir: &Path, line: &str) -> bool {
    let mut child = Command::new("sha256sum")
        .args(["-c", "-"])
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(format!("{line}\n").as_bytes())
        .unwrap();
    child.wait().unwrap().success()
}

/// C4: the official script, saved to a file and run with no stdin and no terminal, writes
/// `~/.local/bin/claude` (the folder made when missing) and says "Installation complete".
#[test]
fn the_claude_script_puts_a_claude_in_local_bin_with_no_stdin() {
    let dir = tempfile::tempdir().unwrap();
    let fake = start(dir.path(), Fault::None);
    let reply = get(fake.url(), "/install.sh");
    assert_eq!(reply.status, 200);
    let script = save(dir.path(), "install.sh", &reply);
    let home = dir.path().join("home");
    std::fs::create_dir(&home).unwrap();
    let out = run_script(&script, &home);
    assert!(out.status.success(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("Installation complete"));
    let claude = home.join(".local/bin/claude");
    let mode = std::fs::metadata(&claude).unwrap().permissions().mode();
    assert_eq!(mode & 0o111, 0o111, "executable");
    let ran = Command::new(&claude).arg("--version").output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "claude target ran: --version\n"
    );
    // The machine's own log of what the installers did in its home (Task 17 reads it).
    assert_eq!(
        std::fs::read_to_string(home.join(HOME_LOG)).unwrap(),
        "claude\n"
    );
}

/// The GitHub CLI's newest release, as `api.github.com` answers it: its tag and each asset's
/// download address on this fake.
#[test]
fn the_latest_release_names_the_version_and_this_fakes_downloads() {
    let dir = tempfile::tempdir().unwrap();
    let fake = start(dir.path(), Fault::None);
    let reply = get(fake.url(), "/repos/cli/cli/releases/latest");
    assert_eq!(reply.status, 200);
    let release: Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(release["tag_name"], format!("v{GH_VERSION}"));
    let assets = release["assets"].as_array().unwrap();
    for name in [archive(), gh_checksums()] {
        let asset = assets.iter().find(|asset| asset["name"] == name.as_str());
        assert_eq!(
            asset.unwrap()["browser_download_url"],
            format!("{}{}", fake.url(), download(&name)),
            "{name}"
        );
    }
}

/// The archive holds `gh_<v>_<os>_<arch>/bin/gh`, the site's `gh`, executable; the checksums
/// file's exact line for it passes the system's `sha256sum -c` (C4, C9).
#[test]
fn the_archive_holds_bin_gh_and_its_checksum_line_passes_sha256sum() {
    let dir = tempfile::tempdir().unwrap();
    let fake = start(dir.path(), Fault::None);
    let name = archive();
    let reply = get(fake.url(), &download(&name));
    assert_eq!(reply.status, 200);
    let tarball = save(dir.path(), &name, &reply);
    let sums = get(fake.url(), &download(&gh_checksums())).text();
    let line = sums
        .lines()
        .find(|line| line.split_whitespace().nth(1) == Some(name.as_str()))
        .unwrap();
    assert!(sha256sum_passes(dir.path(), line), "{line}");
    let unpacked = dir.path().join("unpacked");
    std::fs::create_dir(&unpacked).unwrap();
    let tar = Command::new("tar")
        .arg("-xzf")
        .arg(&tarball)
        .arg("-C")
        .arg(&unpacked)
        .status()
        .unwrap();
    assert!(tar.success());
    let gh = unpacked
        .join(name.trim_end_matches(".tar.gz"))
        .join("bin/gh");
    assert_eq!(
        std::fs::read(&gh).unwrap(),
        std::fs::read(dir.path().join("gh-stub")).unwrap()
    );
    assert_eq!(
        std::fs::metadata(&gh).unwrap().permissions().mode() & 0o111,
        0o111
    );
}

/// P5-R15's first case: the line for the archive is there, and its sum differs.
#[test]
fn a_bad_sum_fault_serves_a_line_that_differs() {
    let dir = tempfile::tempdir().unwrap();
    let fake = start(dir.path(), Fault::BadSum);
    let name = archive();
    save(dir.path(), &name, &get(fake.url(), &download(&name)));
    let sums = get(fake.url(), &download(&gh_checksums())).text();
    let line = sums
        .lines()
        .find(|line| line.ends_with(&format!("  {name}")))
        .unwrap();
    assert!(!sha256sum_passes(dir.path(), line), "{line}");
}

/// P5-R15: no checksums file at all.
#[test]
fn a_no_sums_fault_answers_404_for_the_checksums_file() {
    let dir = tempfile::tempdir().unwrap();
    let fake = start(dir.path(), Fault::NoSums);
    assert_eq!(get(fake.url(), &download(&gh_checksums())).status, 404);
    assert_eq!(get(fake.url(), &download(&archive())).status, 200);
}

/// P5-R15: the checksums file has no line for the archive.
#[test]
fn a_no_line_fault_leaves_the_archive_out_of_the_checksums() {
    let dir = tempfile::tempdir().unwrap();
    let fake = start(dir.path(), Fault::NoLine);
    let sums = get(fake.url(), &download(&gh_checksums())).text();
    assert!(sums.lines().count() > 0, "{sums}");
    assert!(!sums.contains(&archive()), "{sums}");
}

/// Task 3's `a_checksum_line_that_only_contains_the_archive_name_does_not_match`: the one line
/// that holds the archive's name names another file, with the archive's true sum, so a match by
/// substring passes it and an exact match does not.
#[test]
fn a_lookalike_fault_has_only_a_line_that_contains_the_archive_name() {
    let dir = tempfile::tempdir().unwrap();
    let fake = start(dir.path(), Fault::LookalikeLine);
    let name = archive();
    let sums = get(fake.url(), &download(&gh_checksums())).text();
    let holding: Vec<&str> = sums.lines().filter(|line| line.contains(&name)).collect();
    assert_eq!(holding.len(), 1, "{sums}");
    let file = holding[0].split_whitespace().nth(1).unwrap();
    assert_ne!(file, name);
    assert!(file.contains(&name));
}

/// Review Focus 3: with this fault the script reads its stdin to the end first, so a recipe that
/// leaves stdin open hangs, and one that closes it (`</dev/null`) ends.
#[test]
fn the_reads_stdin_fault_script_ends_only_with_stdin_closed() {
    let dir = tempfile::tempdir().unwrap();
    let fake = start(dir.path(), Fault::ReadsStdin);
    let script = save(dir.path(), "install.sh", &get(fake.url(), "/install.sh"));
    let home = dir.path().join("home");
    std::fs::create_dir(&home).unwrap();
    assert!(run_script(&script, &home).status.success());
    let mut open = Command::new("sh")
        .arg(&script)
        .env("HOME", &home)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let began = Instant::now();
    while began.elapsed() < Duration::from_millis(800) {
        assert!(
            open.try_wait().unwrap().is_none(),
            "the script ended with stdin open"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    open.kill().unwrap();
    open.wait().unwrap();
}

/// Each request is one line of the site's log (`GET <path>`), and nothing outside the site is
/// served.
#[test]
fn each_request_is_logged_and_nothing_outside_the_site_is_served() {
    let dir = tempfile::tempdir().unwrap();
    let fake = start(dir.path(), Fault::None);
    std::fs::write(dir.path().join("secret"), "no").unwrap();
    assert_eq!(get(fake.url(), "/../secret").status, 404);
    assert_eq!(get(fake.url(), "/%2e%2e/secret").status, 404);
    assert_eq!(get(fake.url(), "/nope").status, 404);
    get(fake.url(), "/install.sh");
    assert_eq!(
        fake.requests(),
        [
            "GET /../secret",
            "GET /%2e%2e/secret",
            "GET /nope",
            "GET /install.sh"
        ]
    );
}

/// The binary prints `listening <url>` first and serves the site it built.
#[test]
fn the_binary_prints_listening_and_serves_its_site() {
    let dir = tempfile::tempdir().unwrap();
    let site = spec(dir.path(), Fault::None);
    let mut child = Command::new(env!("CARGO_BIN_EXE_fake-installer"))
        .arg("--root")
        .arg(&site.root)
        .arg("--claude")
        .arg(&site.claude)
        .arg("--gh")
        .arg(&site.gh)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let url = line.trim().strip_prefix("listening ").unwrap().to_owned();
    let reply = get(&url, "/install.sh");
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(reply.status, 200);
    assert!(reply.text().starts_with("#!/bin/sh"));
}
