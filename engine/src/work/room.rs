//! Each machine's room (bounded resources, Task 9): the reads of the helper's `room` frame and
//! the wait of new work while a floor holds it.
//!
//! [`follow`] reads the room of each connected machine, on the clone folders its last scan
//! found: every [`OFTEN`] while the machine has a followed Worker or an Item held for its room
//! (`dispatch::room_holds`), else every [`SELDOM`]. Each read goes to the actor as a live fact of
//! the host (`HostEvent::Roomed`, `HostFacts.room`), which the dispatch reads as `Machine.low`:
//! a held Item starts at the first read that finds the room above the floors.
//!
//! [`RoomGate::wait`] is what new work of the executor waits on: a Worker's or an Agent's start,
//! the checks, an own command, an automated QA run and a dev server's start. Right before it, the
//! machine's room is read again when the last read is older than [`FRESH`]; while it is under a
//! floor the work waits, its Items' waits go to the actor (`Live::waits`, "What holds work
//! now"), and the room is read again every [`FRESH`]. Running work is never stopped. A machine
//! whose room was never read, or that is not connected, holds nothing: its room is unknown.
//!
//! What a read leaves out (the helper's extra disk, the memory) is kept from the last read
//! (`Room::after`) only while the data kept is younger than [`KEEP_LIMIT`]. A read that fails
//! or does not answer forgets the machine's last read and tells the actor (`Roomed` with no
//! room): the dispatch then treats the room as unknown, as the gate does.
//!
//! One read of a machine at a time (final review I4): reads asked while one runs share its
//! answer, and [`follow`] asks no read of a machine whose read runs. [`follow`] reads the
//! machines at the same time, so a machine that does not answer delays no other. The helper
//! client sends no second `room` frame while the first has not answered
//! (`HostClient::room`'s [`HostError::Busy`](crate::host::HostError::Busy)): such a machine's
//! room is unknown meanwhile, never absent.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use crate::domain::room::{self, Room};
use crate::domain::worker::FollowedWorker;
use crate::domain::{HostName, ItemId, StartWait};
use crate::host::{HostClient, HostTokens};
use crate::stdio::BatchResults;

/// How often a busy machine's room is read: one with a followed Worker or an Item held for its
/// room.
pub(crate) const OFTEN: Duration = Duration::from_secs(15);

/// How often any other connected machine's room is read.
pub(crate) const SELDOM: Duration = Duration::from_mins(5);

/// How old a read may be when new work starts on its machine: an older one is read again first.
pub(crate) const FRESH: Duration = Duration::from_secs(15);

/// How long one `room` call may take before it counts as no answer.
const READ_LIMIT: Duration = Duration::from_secs(30);

/// How old the data a read left out may be when it is kept from the last read: a few
/// [`OFTEN`] periods. Older, it is unknown.
pub(crate) const KEEP_LIMIT: Duration = Duration::from_mins(1);

/// A tick may come a little before its period ends since the read it measures from; a read
/// this close to due is due.
const MARGIN: Duration = Duration::from_secs(1);

/// One machine's last read: when it began, the room with what it kept, the folders it asked,
/// and when the oldest data in it was read (`at`, or the read a kept disk came from).
struct Read {
    at: Instant,
    room: Room,
    asked: Vec<PathBuf>,
    kept_from: Instant,
}

/// The machines' last reads, shared by [`follow`] and the executor's waits, and each machine's
/// one read at a time.
#[derive(Clone)]
pub(crate) struct RoomGate {
    reads: Arc<Mutex<BTreeMap<HostName, Read>>>,
    /// Each machine's one read at a time, with the count of its reads made.
    reading: Arc<Mutex<BTreeMap<HostName, Arc<tokio::sync::Mutex<u64>>>>>,
    hosts: HostTokens,
    results: BatchResults,
}

impl RoomGate {
    /// A gate with no read yet, on `hosts`, that tells the actor through `results`.
    pub(crate) fn new(hosts: HostTokens, results: BatchResults) -> Self {
        Self {
            reads: Arc::default(),
            reading: Arc::default(),
            hosts,
            results,
        }
    }

    /// Machine `host`'s one read at a time, with the count of its reads made.
    fn one_read(&self, host: &HostName) -> Arc<tokio::sync::Mutex<u64>> {
        Arc::clone(
            self.reading
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(host.clone())
                .or_default(),
        )
    }

    /// Whether a read of machine `host` runs now.
    fn reads_now(&self, host: &HostName) -> bool {
        self.one_read(host).try_lock().is_err()
    }

    /// Machine `host`'s memory size in bytes, as its last read found it: what builds at once's
    /// Auto reads (`work::places`); none before a read, or after a read that failed.
    pub(crate) fn memory_total(&self, host: &HostName) -> Option<u64> {
        lock(&self.reads)
            .get(host)
            .and_then(|read| read.room.memory)
            .map(|memory| memory.total)
    }

    /// When machine `host` was last read, if it was.
    fn read_at(&self, host: &HostName) -> Option<Instant> {
        lock(&self.reads).get(host).map(|read| read.at)
    }

    /// Reads machine `host`'s room now and tells the actor; none when it is not connected, or
    /// did not answer (its last read is then forgotten).
    async fn read(&self, host: &HostName) -> Option<Room> {
        let target = self
            .hosts
            .room_targets()
            .into_iter()
            .find(|(name, _, _)| name == host);
        let (_, client, folders) = target?;
        self.read_on(host, &client, folders).await
    }

    /// [`RoomGate::read`] on `client`, of `folders`.
    async fn read_on(
        &self,
        host: &HostName,
        client: &HostClient,
        folders: Vec<PathBuf>,
    ) -> Option<Room> {
        self.read_within(host, client, folders, READ_LIMIT).await
    }

    /// [`RoomGate::read_on`], the call given `limit`. A read of the machine that runs is waited
    /// for, and its answer taken when it came after this read was asked: one `room` frame
    /// serves every read asked while it ran.
    async fn read_within(
        &self,
        host: &HostName,
        client: &HostClient,
        folders: Vec<PathBuf>,
        limit: Duration,
    ) -> Option<Room> {
        let one = self.one_read(host);
        // None: a read runs now, and its answer serves this one too.
        let made_before = one.try_lock().ok().map(|made| *made);
        let mut made = one.lock().await;
        if made_before != Some(*made) {
            // A read was made since this one was asked: what it found (none: it failed).
            return lock(&self.reads).get(host).map(|read| read.room.clone());
        }
        *made += 1;
        let at = Instant::now();
        let read = match tokio::time::timeout(limit, client.room(&folders)).await {
            Ok(Ok(read)) => read,
            Ok(Err(error)) => {
                tracing::debug!(%host, %error, "the room read failed");
                self.forget(host).await;
                return None;
            }
            Err(_) => {
                tracing::debug!(%host, "the room read did not answer in time");
                self.forget(host).await;
                return None;
            }
        };
        let room = {
            let mut reads = lock(&self.reads);
            let before = reads
                .get(host)
                .filter(|before| may_keep(before.kept_from, at));
            let room = read
                .clone()
                .after(before.map(|b| (&b.room, b.asked.as_slice())), &folders);
            // Something kept: the data is as old as the read it came from.
            let kept_from = match before {
                Some(before) if room != read => before.kept_from,
                _ => at,
            };
            reads.insert(
                host.clone(),
                Read {
                    at,
                    room: room.clone(),
                    asked: folders,
                    kept_from,
                },
            );
            room
        };
        // The actor gone: the engine is ending, and nothing reads the room any more.
        let _ = self
            .results
            .room_read(host.clone(), Some(room.clone()))
            .await;
        Some(room)
    }

    /// Forgets machine `host`'s last read after a read that failed, and tells the actor its
    /// room is unknown, when there was one.
    async fn forget(&self, host: &HostName) {
        if forget(&self.reads, host) {
            // The actor gone: the engine is ending.
            let _ = self.results.room_read(host.clone(), None).await;
        }
    }

    /// Machine `host`'s room, read again first when the last read is older than [`FRESH`].
    async fn fresh(&self, host: &HostName) -> Option<Room> {
        let kept = {
            let reads = lock(&self.reads);
            reads
                .get(host)
                .filter(|read| read.at.elapsed() < FRESH)
                .map(|read| read.room.clone())
        };
        match kept {
            Some(room) => Some(room),
            None => self.read(host).await,
        }
    }

    /// A test's read of machine `host`'s room, as if just read.
    #[cfg(test)]
    pub(crate) fn seed(&self, host: &HostName, room: Room) {
        let at = Instant::now();
        lock(&self.reads).insert(
            host.clone(),
            Read {
                at,
                room,
                asked: Vec::new(),
                kept_from: at,
            },
        );
    }

    /// Waits while machine `host`'s room is under a floor, before new work of `items` runs
    /// there; each change of what they wait for goes to the actor, and at the end that they
    /// wait no more. No machine, or a room not known: no wait.
    pub(crate) async fn wait(&self, host: Option<&HostName>, items: &[ItemId]) {
        let Some(host) = host else {
            return;
        };
        let mut told: Option<StartWait> = None;
        loop {
            let low = self.fresh(host).await.as_ref().and_then(room::low);
            let Some(low) = low else {
                break;
            };
            let wait = low.wait();
            if told != Some(wait) {
                tracing::info!(%host, ?wait, items = items.len(), "new work waits for room");
                self.tell(items, Some(wait)).await;
                told = Some(wait);
            }
            tokio::time::sleep(FRESH).await;
        }
        if told.is_some() {
            tracing::info!(%host, "the room freed: the work goes on");
            self.tell(items, None).await;
        }
    }

    /// Tells the actor that `items` wait for `wait`, or no more.
    async fn tell(&self, items: &[ItemId], wait: Option<StartWait>) {
        for item in items {
            if !self.results.waits(item.clone(), wait).await {
                return;
            }
        }
    }
}

/// Reads each connected machine's room until the executor ends (see the module head):
/// every [`OFTEN`] for a machine that runs a Worker `followed` follows or holds an Item for its
/// room (`held`), every [`SELDOM`] for the others; a machine never read is read at once.
pub(crate) async fn follow(
    gate: RoomGate,
    followed: watch::Receiver<Vec<FollowedWorker>>,
    held: watch::Receiver<BTreeSet<HostName>>,
) {
    let mut tick = tokio::time::interval(OFTEN);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The reads in flight, one per machine at most, dropped with this task.
    let mut reads = tokio::task::JoinSet::new();
    loop {
        tick.tick().await;
        while reads.try_join_next().is_some() {}
        let busy: BTreeSet<HostName> = followed
            .borrow()
            .iter()
            .map(|worker| worker.host.clone())
            .chain(held.borrow().iter().cloned())
            .collect();
        read_due(&gate, gate.hosts.room_targets(), &busy, &mut reads);
    }
}

/// Starts on `reads` a read of each machine of `targets` that is due (every [`OFTEN`] for one
/// in `busy`, else every [`SELDOM`]) and whose read does not run now: the machines are read at
/// the same time, so one that does not answer delays no other (final review I4).
fn read_due(
    gate: &RoomGate,
    targets: Vec<(HostName, HostClient, Vec<PathBuf>)>,
    busy: &BTreeSet<HostName>,
    reads: &mut tokio::task::JoinSet<Option<Room>>,
) {
    for (host, client, folders) in targets {
        let every = if busy.contains(&host) { OFTEN } else { SELDOM };
        if is_due(gate.read_at(&host), every, Instant::now()) && !gate.reads_now(&host) {
            let gate = gate.clone();
            reads.spawn(async move { gate.read_on(&host, &client, folders).await });
        }
    }
}

/// Whether a machine last read at `at` is due at `now` for a read every `every`: never read, or
/// read `every` ago (less [`MARGIN`]).
fn is_due(at: Option<Instant>, every: Duration, now: Instant) -> bool {
    at.is_none_or(|at| now.saturating_duration_since(at) + MARGIN >= every)
}

/// Whether data read at `from` may still be kept at `now` ([`KEEP_LIMIT`]).
fn may_keep(from: Instant, now: Instant) -> bool {
    now.saturating_duration_since(from) < KEEP_LIMIT
}

/// Removes machine `host`'s last read from `reads`; whether there was one.
fn forget(reads: &Mutex<BTreeMap<HostName, Read>>, host: &HostName) -> bool {
    lock(reads).remove(host).is_some()
}

/// The reads' lock; a panic while it was held left whole entries.
fn lock(
    reads: &Mutex<BTreeMap<HostName, Read>>,
) -> std::sync::MutexGuard<'_, BTreeMap<HostName, Read>> {
    reads.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A machine never read is due at once; a busy one every 15 s, a quiet one every 5 minutes.
    #[test]
    fn a_busy_machine_is_read_every_fifteen_seconds_a_quiet_one_every_five_minutes() {
        let at = Instant::now();
        assert!(is_due(None, SELDOM, at));
        assert!(!is_due(Some(at), OFTEN, at + Duration::from_secs(10)));
        assert!(is_due(Some(at), OFTEN, at + Duration::from_millis(14_500)));
        assert!(!is_due(Some(at), SELDOM, at + OFTEN));
        assert!(is_due(Some(at), SELDOM, at + SELDOM));
    }

    /// Fix round 1 (I1): what a read left out is taken from the last read only while the data
    /// kept is younger than a minute, so a chain of reads that leave a disk out ends.
    #[test]
    fn what_a_read_left_out_is_kept_a_minute_at_most() {
        let at = Instant::now();
        assert!(may_keep(at, at + Duration::from_secs(45)));
        assert!(!may_keep(at, at + KEEP_LIMIT));
        assert!(!may_keep(at, at + SELDOM));
    }

    /// A gate with no machine of its own, and what the actor heard.
    #[cfg(unix)]
    fn gate() -> (RoomGate, crate::stdio::HeardWaits) {
        let (results, heard) = crate::stdio::HeardWaits::new();
        let (events, _events) = tokio::sync::mpsc::channel(8);
        let hosts = crate::host::Hosts::with_options(
            Vec::new(),
            events,
            crate::host::HostsOptions::default(),
        );
        (RoomGate::new(hosts.tokens(), results), heard)
    }

    /// Final review I4: reads of a machine asked while one runs share its one `room` frame.
    #[cfg(unix)]
    #[tokio::test]
    async fn reads_asked_together_share_one_room_frame() {
        use crate::host::client::quiet_helper;

        let dir = tempfile::tempdir().unwrap();
        let client = quiet_helper::connect(dir.path(), Some("0.3")).await;
        let (gate, _heard) = gate();
        let host = HostName::new("build-box").unwrap();
        let limit = Duration::from_secs(5);

        let (first, second, third) = tokio::join!(
            gate.read_within(&host, &client, Vec::new(), limit),
            gate.read_within(&host, &client, Vec::new(), limit),
            gate.read_within(&host, &client, Vec::new(), limit),
        );

        assert!(first.is_some() && second == first && third == first);
        assert_eq!(quiet_helper::sent(dir.path()), ["room"]);
    }

    /// Final review I4: the machines are read at the same time, so one that never answers its
    /// `room` delays no other; it gets no second frame while it has not answered, its room
    /// unknown meanwhile, never absent.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_machine_that_never_answers_gets_one_room_frame_and_delays_no_other() {
        use crate::host::client::quiet_helper;

        let (hung_dir, up_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let hung = quiet_helper::connect(hung_dir.path(), None).await;
        let up = quiet_helper::connect(up_dir.path(), Some("0")).await;
        let (gate, _heard) = gate();
        let (stuck, fine) = (
            HostName::new("stuck-box").unwrap(),
            HostName::new("build-box").unwrap(),
        );
        let targets = || {
            vec![
                (stuck.clone(), hung.clone(), Vec::new()),
                (fine.clone(), up.clone(), Vec::new()),
            ]
        };
        let busy = BTreeSet::from([stuck.clone(), fine.clone()]);
        let mut reads = tokio::task::JoinSet::new();

        read_due(&gate, targets(), &busy, &mut reads);
        let first = tokio::time::timeout(Duration::from_secs(5), reads.join_next())
            .await
            .expect("the machine that answers is not held up")
            .unwrap()
            .unwrap();

        assert!(first.is_some(), "the machine that answers was read");
        // The stuck machine's read still runs, and the other is not due: nothing more starts.
        read_due(&gate, targets(), &busy, &mut reads);
        assert_eq!(reads.len(), 1);
        // Its read given up (as at its limit): a read asked now sends no frame and finds the
        // room unknown, never absent.
        reads.abort_all();
        while reads.join_next().await.is_some() {}
        for _ in 0..3 {
            let again = gate
                .read_within(&stuck, &hung, Vec::new(), Duration::from_millis(300))
                .await;
            assert_eq!(again, None);
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(quiet_helper::sent(hung_dir.path()), ["room"]);
    }

    /// Fix round 1 (I1): a read that fails forgets the machine's last read, so the dispatch
    /// treats its room as unknown as the gate does; one never read has nothing to forget.
    #[test]
    fn a_failed_read_forgets_the_last_read() -> Result<(), Box<dyn std::error::Error>> {
        let host = HostName::new("build-box")?;
        let reads = Mutex::new(BTreeMap::new());
        assert!(!forget(&reads, &host), "nothing to tell");
        lock(&reads).insert(
            host.clone(),
            Read {
                at: Instant::now(),
                room: Room::default(),
                asked: Vec::new(),
                kept_from: Instant::now(),
            },
        );
        assert!(forget(&reads, &host));
        assert!(lock(&reads).is_empty());
        Ok(())
    }
}
