//! The engine of `common`, served in this process (Ruling B-T10b): `stdio::run` over
//! in-memory pipes, as `serve` runs it, with a GitHub client whose poll floor is
//! [`POLL`] rather than a minute, so a probe follows another in a moment. `serve`'s own
//! wiring of the client is not what runs here (accepted). The local host's helper is the
//! engine binary, started through a site script that gives it the site's `HOME`, `PATH` and
//! fake `claude` variables and the site's `CLAUDE_CONFIG_DIR`, as the binary's own environment
//! does for `Engine::serve`.
//! Included by `run_poll.rs`, `run_workers.rs` and `run_start.rs`.

#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::io::{self, Write};
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use jarvis_engine::github::{GithubClient, GithubOptions, Url};
use jarvis_engine::host::{Hosts, HostsOptions};
use jarvis_engine::protocol::PROTOCOL_VERSION;
use jarvis_engine::stdio::{Config, Sources};
use jarvis_engine::store::{Store, SystemClock};
use jarvis_engine::work::BoardRunner;
use testkit::github::FakeGithub;
use testkit::proc::script;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc::UnboundedSender;

use crate::common::{Engine, Site};

/// The poll interval's floor here: a probe at most every quarter second.
pub const POLL: Duration = Duration::from_millis(250);

/// Serves `site`'s data folder in process against `fake`, with the local host of `common`;
/// returns once that host is `ok`, logged in, with both clones scanned.
pub fn serve(site: &Site, fake: &FakeGithub) -> Engine {
    serve_with(site, fake, false)
}

/// As [`serve`], with the write guard on when `write_guard`, as `--write-guard` sets it: on
/// the client (every mutation is a log line and a "would …" history line,
/// `GithubOptions::write_guard`) and on the Run's rules (`Config::write_guard`, U18).
pub fn serve_with(site: &Site, fake: &FakeGithub, write_guard: bool) -> Engine {
    connected(site, fake, write_guard).local_host(site)
}

/// As [`serve`], the site's repositories set up on `rows` ([`Engine::local_host_with`]).
pub fn serve_with_setup(site: &Site, fake: &FakeGithub, rows: &serde_json::Value) -> Engine {
    connected(site, fake, false).local_host_with(site, rows)
}

/// As [`serve`], for a site logged out ([`Site::log_out`]): returns once the host says so.
pub fn serve_logged_out(site: &Site, fake: &FakeGithub) -> Engine {
    connected(site, fake, false).local_host_until(site, &crate::common::test_setup(), |host| {
        host["auth"]["gh"]["loggedIn"] == false
    })
}

/// The in-process engine on `site`'s data folder against `fake`, before its handshake.
fn connected(site: &Site, fake: &FakeGithub, write_guard: bool) -> Engine {
    connected_after(
        site,
        fake,
        write_guard,
        "",
        jarvis_engine::host::SCAN_OWED_WAIT,
    )
}

/// As [`serve`], with a helper whose first launch fails and whose next takes a second: the host
/// has no scan yet for that long, as a cold WSL host has none. A Worker's call waits `scan_owed_wait`
/// for it.
pub fn serve_after_a_failed_launch(
    site: &Site,
    fake: &FakeGithub,
    scan_owed_wait: Duration,
) -> Engine {
    let (failed, slowed) = (site.path("helper-failed"), site.path("helper-slowed"));
    let first = format!(
        "[ -f '{0}' ] || {{ touch '{0}'; exit 1; }}\n[ -f '{1}' ] || {{ touch '{1}'; sleep 1; }}\n",
        failed.display(),
        slowed.display()
    );
    connected_after(site, fake, false, &first, scan_owed_wait).local_host(site)
}

fn connected_after(
    site: &Site,
    fake: &FakeGithub,
    write_guard: bool,
    before: &str,
    scan_owed_wait: Duration,
) -> Engine {
    let helper = site.path("bin/jarvis-helper");
    let quoted = |path: &str| format!("'{}'", path.replace('\'', r"'\''"));
    let binary = env!("CARGO_BIN_EXE_jarvis-engine");
    let path_of = |rest: &str| quoted(site.path(rest).to_str().unwrap());
    script(
        &helper,
        &format!(
            // GIT_ALLOW_PROTOCOL: a clone the engine starts (P5-R38) takes only local files,
            // never GitHub's.
            // SHELL: one that reads no profile, so the probe's `PATH` is the site's (issue #24).
            "#!/bin/sh\n{before}unset RUST_LOG\nexport HOME={} PATH={} SHELL={} FAKE_CLAUDE_FIXTURES={} \
             FAKE_CLAUDE_LOG={} CLAUDE_CONFIG_DIR={} GIT_ALLOW_PROTOCOL=file\nexec {} \"$@\"\n",
            path_of("home"),
            path_of("path"),
            path_of("plain-shell"),
            path_of("claude"),
            path_of("claude.log"),
            quoted(site.claude_config().to_str().unwrap()),
            quoted(binary),
        ),
    );
    let data = site.path("data");
    let url = fake.url().to_owned();
    let (input, mut received) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    let (lines_tx, lines) = mpsc::channel();
    let served = thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let store = Store::open(&data, Arc::new(SystemClock)).unwrap();
            let (host_tx, host_events) = tokio::sync::mpsc::channel(64);
            let hosts = Hosts::with_options(
                store.hosts().as_slice().to_vec(),
                host_tx,
                HostsOptions {
                    local_helper: Some(helper),
                    scan_owed_wait,
                    ..HostsOptions::default()
                },
            );
            let github = GithubClient::new(
                Url::parse(&url).unwrap(),
                Arc::new(hosts.tokens()),
                Arc::new(SystemClock),
                GithubOptions {
                    min_poll: POLL,
                    write_guard,
                    ..GithubOptions::default()
                },
            );
            let sources = Sources {
                github: github.state(),
                runner: Arc::new(BoardRunner::new(github, hosts.tokens())),
                hosts,
                host_events,
                tailnet: Arc::new(jarvis_engine::tailnet::NoTailnet),
            };
            let (shell, engine) = tokio::io::duplex(1 << 20);
            let (engine_in, engine_out) = tokio::io::split(engine);
            let (shell_read, mut shell_write) = tokio::io::split(shell);
            tokio::spawn(async move {
                while let Some(bytes) = received.recv().await {
                    if shell_write.write_all(&bytes).await.is_err() {
                        return;
                    }
                }
                // The test's stdin closed: the engine reads its end.
                let _ = shell_write.shutdown().await;
            });
            tokio::spawn(async move {
                let mut frames = BufReader::new(shell_read).lines();
                while let Ok(Some(line)) = frames.next_line().await {
                    if lines_tx.send(line).is_err() {
                        return;
                    }
                }
            });
            let config = Config {
                dev: true,
                protocol: PROTOCOL_VERSION,
                write_guard,
            };
            let ended =
                jarvis_engine::stdio::run(store, sources, config, engine_in, engine_out).await;
            format!("the in-process engine ended: {ended:?}")
        })
    });
    Engine::connect(Box::new(Input(input)), lines, served, None).reading(fake)
}

/// The engine's stdin: each write goes to the task that writes the shell's end.
struct Input(UnboundedSender<Vec<u8>>);

impl Write for Input {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .send(bytes.to_vec())
            .map_err(|_| io::Error::other("the in-process engine ended"))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
