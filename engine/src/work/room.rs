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

/// A tick may come a little before its period ends since the read it measures from; a read
/// this close to due is due.
const MARGIN: Duration = Duration::from_secs(1);

/// One machine's last read, and when it began.
struct Read {
    at: Instant,
    room: Room,
}

/// The machines' last reads, shared by [`follow`] and the executor's waits.
#[derive(Clone)]
pub(crate) struct RoomGate {
    reads: Arc<Mutex<BTreeMap<HostName, Read>>>,
    hosts: HostTokens,
    results: BatchResults,
}

impl RoomGate {
    /// A gate with no read yet, on `hosts`, that tells the actor through `results`.
    pub(crate) fn new(hosts: HostTokens, results: BatchResults) -> Self {
        Self {
            reads: Arc::default(),
            hosts,
            results,
        }
    }

    /// When machine `host` was last read, if it was.
    fn read_at(&self, host: &HostName) -> Option<Instant> {
        lock(&self.reads).get(host).map(|read| read.at)
    }

    /// Reads machine `host`'s room now and tells the actor; none when it is not connected or
    /// did not answer (its last read stays).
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
        let at = Instant::now();
        let read = match tokio::time::timeout(READ_LIMIT, client.room(&folders)).await {
            Ok(Ok(read)) => read,
            Ok(Err(error)) => {
                tracing::debug!(%host, %error, "the room read failed");
                return None;
            }
            Err(_) => {
                tracing::debug!(%host, "the room read did not answer in time");
                return None;
            }
        };
        let room = {
            let mut reads = lock(&self.reads);
            let room = read.after(reads.get(host).map(|before| &before.room), &folders);
            reads.insert(
                host.clone(),
                Read {
                    at,
                    room: room.clone(),
                },
            );
            room
        };
        // The actor gone: the engine is ending, and nothing reads the room any more.
        let _ = self.results.room_read(host.clone(), room.clone()).await;
        Some(room)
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
    loop {
        tick.tick().await;
        let busy: BTreeSet<HostName> = followed
            .borrow()
            .iter()
            .map(|worker| worker.host.clone())
            .chain(held.borrow().iter().cloned())
            .collect();
        for (host, client, folders) in gate.hosts.room_targets() {
            let every = if busy.contains(&host) { OFTEN } else { SELDOM };
            if is_due(gate.read_at(&host), every, Instant::now()) {
                gate.read_on(&host, &client, folders).await;
            }
        }
    }
}

/// Whether a machine last read at `at` is due at `now` for a read every `every`: never read, or
/// read `every` ago (less [`MARGIN`]).
fn is_due(at: Option<Instant>, every: Duration, now: Instant) -> bool {
    at.is_none_or(|at| now.saturating_duration_since(at) + MARGIN >= every)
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
}
