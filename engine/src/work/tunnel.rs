//! The QA tunnels of a Run (spec §4.8): with no QA address, while a `qa` Question is open on an
//! `ssh` host, `ssh -L <port>:127.0.0.1:<port> -- <alias> cat` makes the Worker's `localhost:<port>`
//! link work on this machine. What is wanted is the domain's ([`crate::domain::qa::tunnels_wanted`]); the
//! actor writes it after each commit, as it does the Workers the agents poll follows.
//!
//! A tunnel whose key goes is ended, not aborted: its `ssh` is killed and awaited, and a new
//! tunnel of the same key waits for that end, so it never finds the port its own earlier `ssh`
//! still holds. The tunnels end with the Run: this task goes with the Run's, each tunnel's task
//! with it, and `kill_on_drop` kills each `ssh`, which frees its port. An engine killed by
//! SIGKILL runs none of that: its end of each `ssh`'s stdin closes, `ssh` passes the EOF, the
//! remote `cat` ends, and the session and the port go with it. Under the write guard none is
//! wanted.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::domain::WorkOutcome;
use crate::domain::qa::TunnelKey;
use crate::host::client::{last_reason, log_stderr};
use crate::host::{self, ssh};

/// The waits before each new try of a tunnel that ended while it was wanted. After the last, it
/// stays failed until its key goes and comes back.
const RETRY_WAITS: [Duration; 3] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(60),
];

/// How long a tunnel must have run for its next loss to start [`RETRY_WAITS`] over: a link lost
/// once an hour is no port that stays taken.
const STABLE_AFTER: Duration = Duration::from_secs(60);

/// How long `ssh`'s stderr may stay open past its exit: a `ProxyCommand` it left can hold it.
const STDERR_GRACE: Duration = Duration::from_secs(1);

/// How `ssh` words a local port that is taken, above its last line. The words are known from
/// OpenSSH, not seen here: no real sshd runs in a test, so the real try checks them. With other
/// words the reason is `ssh`'s last line, which still says the forward failed.
const PORT_TAKEN: &str = "Address already in use";

/// Follows the tunnels `wanted` names, through `program`, until the Run ends or the actor is gone.
pub(super) async fn follow(
    program: PathBuf,
    mut wanted: watch::Receiver<BTreeSet<TunnelKey>>,
    out: mpsc::UnboundedSender<WorkOutcome>,
) {
    let mut tunnels = Tunnels::new(program, out);
    loop {
        let now = wanted.borrow_and_update().clone();
        tunnels.reconcile(&now);
        if wanted.changed().await.is_err() {
            return;
        }
    }
}

/// When a tunnel tries again.
#[derive(Debug, Clone)]
struct Retries {
    waits: &'static [Duration],
    used: usize,
    stable_after: Duration,
}

impl Retries {
    /// The wait before the next try after a tunnel that ran for `ran`; none once it stays failed.
    fn after(&mut self, ran: Duration) -> Option<Duration> {
        if ran >= self.stable_after {
            self.used = 0;
        }
        let wait = self.waits.get(self.used).copied();
        self.used += 1;
        wait
    }
}

/// The running tunnels, one per key. A key whose tunnel stays failed keeps its finished entry, so
/// it is not tried again until the key goes and comes back.
struct Tunnels {
    program: PathBuf,
    out: mpsc::UnboundedSender<WorkOutcome>,
    retries: Retries,
    running: BTreeMap<TunnelKey, Tunnel>,
    /// The tasks of the tunnels whose key went, until each ends: a new tunnel of the key waits
    /// for it. Dropped with the Run, each goes on to its own end.
    ending: BTreeMap<TunnelKey, JoinHandle<()>>,
}

impl Tunnels {
    fn new(program: PathBuf, out: mpsc::UnboundedSender<WorkOutcome>) -> Self {
        Self {
            program,
            out,
            retries: Retries {
                waits: &RETRY_WAITS,
                used: 0,
                stable_after: STABLE_AFTER,
            },
            running: BTreeMap::new(),
            ending: BTreeMap::new(),
        }
    }

    /// Ends each tunnel no longer in `wanted` and starts each new one. A key that went and came
    /// back starts over, once its earlier tunnel has ended.
    fn reconcile(&mut self, wanted: &BTreeSet<TunnelKey>) {
        self.ending.retain(|_, task| !task.is_finished());
        let gone: Vec<TunnelKey> = self
            .running
            .keys()
            .filter(|key| !wanted.contains(*key))
            .cloned()
            .collect();
        for key in gone {
            if let Some(tunnel) = self.running.remove(&key) {
                self.ending.insert(key, tunnel.end());
            }
        }
        for key in wanted {
            if !self.running.contains_key(key) {
                let (stop, stopped) = oneshot::channel();
                let task = tokio::spawn(keep_open(
                    self.program.clone(),
                    key.clone(),
                    self.out.clone(),
                    self.retries.clone(),
                    Ends {
                        before: self.ending.remove(key),
                        stopped,
                    },
                ));
                self.running.insert(key.clone(), Tunnel { task, stop });
            }
        }
    }
}

/// The Run's end: each running tunnel's task aborted, and `kill_on_drop` kills its `ssh`.
impl Drop for Tunnels {
    fn drop(&mut self) {
        for tunnel in self.running.values() {
            tunnel.task.abort();
        }
    }
}

/// One tunnel's task and its stop.
struct Tunnel {
    task: JoinHandle<()>,
    stop: oneshot::Sender<()>,
}

impl Tunnel {
    /// Asks the task to end; its handle, which ends once the `ssh` has been killed and awaited.
    fn end(self) -> JoinHandle<()> {
        let _ = self.stop.send(());
        self.task
    }
}

/// What a tunnel's task waits on beside its `ssh`: the end of its key's earlier tunnel, before it
/// starts, and its own stop.
struct Ends {
    before: Option<JoinHandle<()>>,
    stopped: oneshot::Receiver<()>,
}

/// Runs `key`'s `ssh`, and again after each end by `retries`, each end sent as a
/// [`WorkOutcome::TunnelFailed`]. The line's once-per-round is the domain's.
async fn keep_open(
    program: PathBuf,
    key: TunnelKey,
    out: mpsc::UnboundedSender<WorkOutcome>,
    mut retries: Retries,
    ends: Ends,
) {
    let Ends {
        before,
        mut stopped,
    } = ends;
    // The domain refuses some tunnels outright: one failure with why, and no `ssh`.
    if let Some(reason) = key.refusal() {
        let _ = out.send(WorkOutcome::TunnelFailed { key, reason });
        return;
    }
    // Awaited whole, even when this one is stopped meanwhile: a later tunnel of the key waits
    // only on this task, so it must not end before the one it follows.
    if let Some(before) = before {
        let _ = before.await;
    }
    if !matches!(stopped.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
        return;
    }
    loop {
        let began = Instant::now();
        let Some(reason) = run_once(&program, &key, &mut stopped).await else {
            return;
        };
        tracing::warn!(host = %key.host, port = key.port, %reason, "a QA tunnel ended");
        let failed = WorkOutcome::TunnelFailed {
            key: key.clone(),
            reason,
        };
        if out.send(failed).is_err() {
            return;
        }
        let Some(wait) = retries.after(began.elapsed()) else {
            return;
        };
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            _ = &mut stopped => return,
        }
    }
}

/// Runs `key`'s `ssh` to its end, and says why it ended; none when `stopped` ended it, the `ssh`
/// killed and awaited. Dropped, it kills the `ssh`.
async fn run_once(
    program: &Path,
    key: &TunnelKey,
    stopped: &mut oneshot::Receiver<()>,
) -> Option<String> {
    let mut command = ssh::tunnel_command(program, &key.alias, key.port);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = match host::spawn(command).await {
        Ok(child) => child,
        Err(error) => return Some(format!("ssh did not start: {error}")),
    };
    // Held to the end: `Child::wait` closes a stdin the child still holds, and its close ends the
    // tunnel. This handle going with the engine is what ends the `ssh` of a killed engine.
    let _stdin = child.stdin.take();
    let tail = Arc::new(Mutex::new(String::new()));
    let reader = child.stderr.take().map(|stderr| {
        tokio::spawn(log_stderr(
            "QA tunnel",
            stderr,
            child.id(),
            Arc::clone(&tail),
        ))
    });
    let status = tokio::select! {
        status = child.wait() => status,
        _ = stopped => {
            // Killed and reaped, so the port is free before a new tunnel of the key asks for it.
            let _ = child.kill().await;
            if let Some(reader) = reader {
                reader.abort();
            }
            return None;
        }
    };
    if let Some(mut reader) = reader {
        let _ = tokio::time::timeout(STDERR_GRACE, &mut reader).await;
        reader.abort();
    }
    let tail = tail.lock().unwrap_or_else(PoisonError::into_inner);
    let exited = match &status {
        Ok(status) => format!("ssh exited: {status}"),
        Err(error) => format!("ssh could not be awaited: {error}"),
    };
    Some(reason_of(&tail, &exited))
}

/// Why a tunnel ended, from `ssh`'s stderr tail: the line that says the port is taken (ssh's last
/// line then, "Could not request local forwarding.", says less), else its last, else `exited`.
fn reason_of(tail: &str, exited: &str) -> String {
    tail.lines()
        .rfind(|line| line.contains(PORT_TAKEN))
        .or_else(|| last_reason(tail))
        .map_or_else(|| exited.to_owned(), |line| line.trim().to_owned())
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::collections::BTreeSet;
    use std::net::{TcpListener, TcpStream};
    use std::path::{Path, PathBuf};
    use std::process::Stdio;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use tempfile::TempDir;
    use testkit::proc::script;
    use testkit::ssh::stub_ssh;
    use tokio::net::TcpSocket;
    use tokio::sync::{mpsc, oneshot};

    use super::{RETRY_WAITS, Retries, STABLE_AFTER, Tunnels, reason_of};
    use crate::domain::HostName;
    use crate::domain::WorkOutcome;
    use crate::domain::qa::TunnelKey;
    use crate::host::ssh;

    const WAIT: Duration = Duration::from_secs(10);
    const SHORT: [Duration; 3] = [Duration::from_millis(10); 3];

    /// The stub `ssh`, logging each tunnel's argv.
    struct Site {
        dir: TempDir,
        program: PathBuf,
    }

    impl Site {
        fn new() -> Self {
            let dir = TempDir::new().unwrap();
            let program = dir.path().join("ssh");
            script(
                &program,
                &format!(
                    "#!/bin/sh\nSTUB_SSH_LOG='{log}' exec '{stub}' \"$@\"\n",
                    log = dir.path().join("ssh.log").display(),
                    stub = stub_ssh().unwrap().display(),
                ),
            );
            Self { dir, program }
        }

        /// The argv each tunnel started with.
        fn starts(&self) -> Vec<String> {
            std::fs::read_to_string(self.dir.path().join("ssh.log"))
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect()
        }

        /// Tunnels that wait `waits` before their tries, and what they send.
        fn tunnels(
            &self,
            waits: &'static [Duration],
        ) -> (Tunnels, mpsc::UnboundedReceiver<WorkOutcome>) {
            let (out, failed) = mpsc::unbounded_channel();
            let mut tunnels = Tunnels::new(self.program.clone(), out);
            tunnels.retries = Retries {
                waits,
                used: 0,
                stable_after: STABLE_AFTER,
            };
            (tunnels, failed)
        }
    }

    /// A port nothing listens on now, and no other test of this process was given.
    ///
    /// The port is bound but never listened on: a listener here would outlive its drop in any
    /// process another test forks meanwhile, until that child's `exec` closes it, and `listens`
    /// would connect to it before this test's `ssh` ran. `SO_REUSEADDR` lets the stub bind the
    /// port beside such a copy. A port handed out before, the kernel's again once its socket
    /// went, is drawn anew, the sockets held meanwhile so the draw moves on.
    fn free_port() -> u16 {
        static GIVEN: Mutex<BTreeSet<u16>> = Mutex::new(BTreeSet::new());
        let mut drawn = Vec::new();
        loop {
            let socket = TcpSocket::new_v4().unwrap();
            socket.set_reuseaddr(true).unwrap();
            socket.bind(([127, 0, 0, 1], 0).into()).unwrap();
            let port = socket.local_addr().unwrap().port();
            if GIVEN.lock().unwrap().insert(port) {
                return port;
            }
            drawn.push(socket);
        }
    }

    fn key(alias: &str, port: u16) -> TunnelKey {
        TunnelKey {
            host: HostName::new(alias).unwrap(),
            alias: alias.to_owned(),
            port,
        }
    }

    fn wanted(keys: &[&TunnelKey]) -> BTreeSet<TunnelKey> {
        keys.iter().map(|key| (*key).clone()).collect()
    }

    /// Waits until `port` listens.
    async fn listens(port: u16) {
        let deadline = Instant::now() + WAIT;
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(Instant::now() < deadline, "port {port} never listened");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Waits until a connect to `port` is refused: nothing listens there. Read until refused,
    /// not once: Linux ends a killed process's listening socket a moment after the process is
    /// reaped (a listener no process holds answered a connect under load, issue #71).
    async fn unheard(port: u16) {
        let deadline = Instant::now() + WAIT;
        while TcpStream::connect(("127.0.0.1", port)).is_ok() {
            assert!(Instant::now() < deadline, "port {port} still listens");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Waits until `port` can be bound: whatever held it is gone.
    async fn freed(port: u16) {
        let deadline = Instant::now() + WAIT;
        while TcpListener::bind(("127.0.0.1", port)).is_err() {
            assert!(Instant::now() < deadline, "port {port} was never freed");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// The next failure's key and reason.
    async fn failure(failed: &mut mpsc::UnboundedReceiver<WorkOutcome>) -> (TunnelKey, String) {
        let outcome = tokio::time::timeout(WAIT, failed.recv())
            .await
            .expect("a failure in time")
            .unwrap();
        let WorkOutcome::TunnelFailed { key, reason } = outcome else {
            panic!("{outcome:?}");
        };
        (key, reason)
    }

    /// Plays a lost link on `port`'s stub.
    fn cut(port: u16) {
        use std::io::Write as _;

        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.write_all(b"cut").unwrap();
    }

    #[tokio::test]
    async fn one_process_per_key_and_it_ends_when_the_key_goes() {
        let site = Site::new();
        let (mut tunnels, mut failed) = site.tunnels(&SHORT);
        let (first, second) = (free_port(), free_port());
        let (a, b) = (key("acme-box", first), key("acme-box", second));

        tunnels.reconcile(&wanted(&[&a, &b]));
        listens(first).await;
        listens(second).await;
        // The same set again starts nothing: a second `ssh` would fail on the taken port.
        tunnels.reconcile(&wanted(&[&a, &b]));
        assert_eq!(site.starts().len(), 2, "{:?}", site.starts());

        tunnels.reconcile(&wanted(&[&b]));
        freed(first).await;
        listens(second).await;
        tunnels.reconcile(&BTreeSet::new());
        freed(second).await;
        assert!(failed.try_recv().is_err(), "an ended tunnel is no failure");
        assert_eq!(site.starts().len(), 2);
    }

    #[tokio::test]
    async fn the_process_runs_the_verbatim_argv() {
        let site = Site::new();
        let (mut tunnels, _failed) = site.tunnels(&SHORT);
        let port = free_port();

        tunnels.reconcile(&wanted(&[&key("acme-box", port)]));
        listens(port).await;

        assert_eq!(
            site.starts(),
            [format!(
                "-T -o BatchMode=yes -o ServerAliveInterval=15 -o ServerAliveCountMax=3 \
                 -o ConnectTimeout=20 -o StrictHostKeyChecking=accept-new \
                 -o ControlPath=none -o ExitOnForwardFailure=yes -L {port}:127.0.0.1:{port} -- acme-box cat"
            )]
        );
    }

    /// An engine that dies closes its end of the pipe, with no one to kill the `ssh`: the remote
    /// `cat` reads its end, and the session and the port go with it.
    #[tokio::test]
    async fn a_closed_stdin_ends_the_call_and_frees_the_port_with_no_kill() {
        let site = Site::new();
        let port = free_port();
        let mut child = ssh::tunnel_command(&site.program, "acme-box", port)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        listens(port).await;

        drop(stdin);

        let status = tokio::time::timeout(WAIT, child.wait())
            .await
            .expect("the call ends on its own")
            .unwrap();
        assert!(status.success(), "{status}");
        freed(port).await;
    }

    /// The tunnel lasts as long as the engine holds the pipe: `Child::wait` alone would close it.
    #[tokio::test]
    async fn a_running_tunnel_stays_while_the_engine_holds_its_stdin() {
        let site = Site::new();
        let (mut tunnels, mut failed) = site.tunnels(&[]);
        let port = free_port();

        tunnels.reconcile(&wanted(&[&key("acme-box", port)]));
        listens(port).await;
        tokio::time::sleep(Duration::from_millis(500)).await;

        assert!(failed.try_recv().is_err(), "it did not end");
        listens(port).await;
    }

    #[tokio::test]
    async fn the_tunnels_end_when_the_run_stops() {
        let site = Site::new();
        let (mut tunnels, _failed) = site.tunnels(&SHORT);
        let port = free_port();
        tunnels.reconcile(&wanted(&[&key("acme-box", port)]));
        listens(port).await;

        drop(tunnels);

        freed(port).await;
    }

    /// A key gone and back across two updates: the new `ssh` starts once the old one has ended,
    /// so it never finds the port its own earlier tunnel still holds. No retries: a taken port
    /// would stay failed.
    #[tokio::test]
    async fn a_key_gone_and_back_starts_its_ssh_once_the_old_one_ended() {
        let site = Site::new();
        let (mut tunnels, mut failed) = site.tunnels(&[]);
        let port = free_port();
        let one = wanted(&[&key("acme-box", port)]);
        tunnels.reconcile(&one);
        listens(port).await;

        tunnels.reconcile(&BTreeSet::new());
        tunnels.reconcile(&one);

        let deadline = Instant::now() + WAIT;
        while site.starts().len() < 2 {
            assert!(
                Instant::now() < deadline,
                "{:?} {:?}",
                site.starts(),
                failed.try_recv()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(failed.try_recv().is_err(), "the new tunnel did not fail");
        listens(port).await;
    }

    /// A key that went is ended, not aborted: its task ends once its `ssh` has, port freed.
    #[tokio::test]
    async fn a_tunnel_whose_key_goes_ends_once_its_ssh_has() {
        let site = Site::new();
        let (mut tunnels, mut failed) = site.tunnels(&[]);
        let port = free_port();
        let one = key("acme-box", port);
        tunnels.reconcile(&wanted(&[&one]));
        listens(port).await;

        tunnels.reconcile(&BTreeSet::new());
        let ending = tunnels.ending.remove(&one).expect("an ending tunnel");
        tokio::time::timeout(WAIT, ending)
            .await
            .expect("it ends")
            .expect("it ended on its own, not aborted");

        // Nothing listens there now. Not a bind: another test process's outgoing connection may
        // take the freed port as its local port (both draw from the kernel's ephemeral range),
        // and a bind then fails beside it with or without SO_REUSEADDR (CI run 46312888624, under
        // 16 nextest threads). Such a socket never listens, so a connect is still refused.
        unheard(port).await;
        assert!(failed.try_recv().is_err(), "an ended tunnel is no failure");
    }

    /// The new tunnel of a key waits for the end of the key's last one before it runs `ssh`.
    #[tokio::test]
    async fn a_new_tunnel_waits_for_its_keys_last_one_to_end() {
        let site = Site::new();
        let (mut tunnels, _failed) = site.tunnels(&[]);
        let port = free_port();
        let one = key("acme-box", port);
        let (end, ended) = oneshot::channel::<()>();
        tunnels.ending.insert(
            one.clone(),
            tokio::spawn(async move {
                let _ = ended.await;
            }),
        );

        tunnels.reconcile(&wanted(&[&one]));
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(site.starts(), Vec::<String>::new());

        end.send(()).unwrap();
        listens(port).await;
        assert_eq!(site.starts().len(), 1);
    }

    #[tokio::test]
    async fn a_taken_port_fails_with_why_and_stays_failed_after_its_tries() {
        let site = Site::new();
        let (mut tunnels, mut failed) = site.tunnels(&SHORT);
        let port = free_port();
        let taken = TcpListener::bind(("127.0.0.1", port)).unwrap();
        let wanted_one = wanted(&[&key("acme-box", port)]);

        tunnels.reconcile(&wanted_one);

        for _ in 0..=SHORT.len() {
            let (failed_key, reason) = failure(&mut failed).await;
            assert_eq!(failed_key.port, port);
            assert_eq!(
                reason,
                format!("bind [127.0.0.1]:{port}: Address already in use")
            );
        }
        // Stays failed: the channel is open, nothing more comes, and the set again starts nothing.
        tunnels.reconcile(&wanted_one);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(failed.try_recv().is_err());
        assert_eq!(site.starts().len(), SHORT.len() + 1);

        // Its key goes and comes back, the port free now: a new round's tunnel.
        drop(taken);
        tunnels.reconcile(&BTreeSet::new());
        tunnels.reconcile(&wanted_one);
        listens(port).await;
    }

    #[tokio::test]
    async fn two_hosts_asking_one_local_port_the_second_fails_as_taken() {
        let site = Site::new();
        let (mut tunnels, mut failed) = site.tunnels(&[]);
        let port = free_port();
        let (a, b) = (key("acme-box", port), key("other-box", port));
        tunnels.reconcile(&wanted(&[&a]));
        listens(port).await;

        tunnels.reconcile(&wanted(&[&a, &b]));

        let (failed_key, reason) = failure(&mut failed).await;
        assert_eq!(failed_key, b);
        assert!(reason.contains("Address already in use"), "{reason}");
        listens(port).await;
    }

    #[tokio::test]
    async fn a_lost_tunnel_comes_back_while_wanted() {
        let site = Site::new();
        let (mut tunnels, mut failed) = site.tunnels(&SHORT);
        let port = free_port();
        tunnels.reconcile(&wanted(&[&key("acme-box", port)]));
        listens(port).await;

        cut(port);

        let (_, reason) = failure(&mut failed).await;
        assert_eq!(reason, "Timeout, server acme-box not responding.");
        let deadline = Instant::now() + WAIT;
        while site.starts().len() < 2 {
            assert!(Instant::now() < deadline, "{:?}", site.starts());
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        listens(port).await;
    }

    /// The domain refuses a port below 1024: no `ssh` runs, one failure with why, no retry.
    #[tokio::test]
    async fn a_refused_port_runs_no_ssh_and_fails_once_with_the_domains_reason() {
        let site = Site::new();
        let (mut tunnels, mut failed) = site.tunnels(&SHORT);

        tunnels.reconcile(&wanted(&[&key("acme-box", 80)]));

        let (failed_key, reason) = failure(&mut failed).await;
        assert_eq!(failed_key.port, 80);
        assert_eq!(reason, key("acme-box", 80).refusal().unwrap());
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(failed.try_recv().is_err(), "no retry");
        assert_eq!(site.starts(), Vec::<String>::new());
    }

    #[tokio::test]
    async fn a_host_that_is_down_says_ssh_own_line() {
        let site = Site::new();
        let (mut tunnels, mut failed) = site.tunnels(&[]);

        tunnels.reconcile(&wanted(&[&key("down", free_port())]));

        let (_, reason) = failure(&mut failed).await;
        assert_eq!(
            reason,
            "ssh: connect to host down port 22: Connection refused"
        );
    }

    #[tokio::test]
    async fn an_ssh_that_does_not_start_says_so() {
        let (out, mut failed) = mpsc::unbounded_channel();
        let mut tunnels = Tunnels::new(Path::new("/nonexistent/ssh").to_owned(), out);
        tunnels.retries.waits = &[];

        tunnels.reconcile(&wanted(&[&key("acme-box", free_port())]));

        let (_, reason) = failure(&mut failed).await;
        assert!(reason.starts_with("ssh did not start: "), "{reason}");
    }

    #[test]
    fn the_retries_are_5_15_and_60_seconds_then_it_stays_failed() {
        let mut retries = Retries {
            waits: &RETRY_WAITS,
            used: 0,
            stable_after: STABLE_AFTER,
        };
        let at_once = Duration::ZERO;
        let seconds: Vec<Option<u64>> = (0..4)
            .map(|_| retries.after(at_once).map(|wait| wait.as_secs()))
            .collect();
        assert_eq!(seconds, [Some(5), Some(15), Some(60), None]);
    }

    #[test]
    fn a_tunnel_that_ran_a_while_starts_the_retries_over() {
        let mut retries = Retries {
            waits: &RETRY_WAITS,
            used: 0,
            stable_after: STABLE_AFTER,
        };
        for _ in 0..4 {
            retries.after(Duration::ZERO);
        }
        assert_eq!(retries.after(STABLE_AFTER), Some(RETRY_WAITS[0]));
    }

    #[test]
    fn the_reason_is_the_line_about_the_port_else_the_last_else_the_exit() {
        let taken = "bind [127.0.0.1]:4110: Address already in use\n\
                     channel_setup_fwd_listener_tcpip: cannot listen to port: 4110\n\
                     Could not request local forwarding.\n";
        assert_eq!(
            reason_of(taken, "exit"),
            "bind [127.0.0.1]:4110: Address already in use"
        );
        assert_eq!(
            reason_of("Warning: new key\nConnection closed\n\n", "exit"),
            "Connection closed"
        );
        assert_eq!(reason_of("Warning: new key\n", "exit"), "exit");
        assert_eq!(
            reason_of("", "ssh exited: signal 9"),
            "ssh exited: signal 9"
        );
    }
}
