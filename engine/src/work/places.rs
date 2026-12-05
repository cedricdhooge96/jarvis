//! Each machine's two limits (bounded resources, Task 10): its build places and its model
//! places, so many Items that reach the same step together never use up a machine's memory.
//!
//! A **build place** is held by a build: the checks, an own command, an automated QA run
//! ([`Lease::Run`], for as long as it runs), and each Worker's start or resume
//! ([`Lease::Worker`]). A Worker's lease stays after its start or resume landed
//! ([`Place::landed`]) until the agents poll reads its session idle or gone: the poll tells
//! [`Places::busy_workers`] which followed Workers of a machine it read and which of them run a
//! turn now, and a busy Worker holds a place whatever its lease. A landing the poll did not
//! read is kept through the first poll of its machine after it (that poll may have listed the
//! followed Workers before the start's commit made it one). A Worker counts once, however many
//! leases name it. Once the poll follows no Worker, none holds a place ([`Places::no_workers`]).
//!
//! A **model place** is held by a one-shot model call (`claude -p`): a review, an own review,
//! a fresh agent, the QA author, the plan reviewer, the design check, a setup read, an issue
//! draft. Ratings keep their own [`RATINGS_AT_ONCE`](crate::domain::RATINGS_AT_ONCE).
//!
//! Each machine's limits are [`Places::limits`]': `HostSettings.buildsAtOnce` (Auto: the
//! machine's memory over 4 GiB) and `callsAtOnce`; 2 and 4 before the executor first says.
//! Work that finds every place in use waits in its turn (first come, first served, per machine
//! and kind) and says so once (`waits(true)`, then `waits(false)` as it gets its place): the
//! executor tells the actor (`Live.waits`, the HUD's BUILD PLACE and MODEL PLACE). A lower
//! limit stops nothing that runs; a higher one lets waiting work go at once. Work of no known
//! machine waits for no place.
//!
//! A build that waited for its place reads its machine's room again once it holds it, and waits
//! for room there, still holding the place ([`PlaceGate::build`]): a place can take a busy
//! Worker's whole turn to free, and the room read that let the build through is that old by
//! then. Its BUILD PLACE is cleared (and the actor told) before that read, so a room wait the
//! read tells is never cleared by the late word of the place. A call of no Item (a setup read,
//! an issue draft) says its MODEL PLACE wait to its own teller ([`PlaceGate::call_for`]).
//!
//! After an engine restart the places start empty: the executor counts the followed Workers as
//! busy until the first agents poll, which then reads which are (Review Focus 5).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{mpsc, oneshot, watch};

use super::room::{self, RoomGate};
use crate::domain::repo_setup::MachineTie;
use crate::domain::{
    AUTO_BUILDS_UNREAD, DEFAULT_CALLS_AT_ONCE, HostName, ItemId, RepoName, StartWait,
};
use crate::host::{HostTokens, RatingHost};

/// What a build place is taken for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Lease {
    /// Item's Worker's start or resume: the place stays once it landed ([`Place::landed`])
    /// until the agents poll reads the session idle or gone.
    Worker(ItemId),
    /// A run that holds its place while it runs (the checks, an own command, an automated QA
    /// run), named for the log.
    Run(String),
}

/// The two kinds of place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Build,
    Call,
}

/// One machine's places.
#[derive(Debug)]
struct Machine {
    /// Its build places (`buildsAtOnce`).
    builds: u8,
    /// Its model places (`callsAtOnce`).
    calls: u8,
    /// The runs holding a build place.
    runs: usize,
    /// The calls holding a model place.
    calls_held: usize,
    /// The Workers whose start or resume holds a lease now, each with its count of leases.
    starting: BTreeMap<ItemId, usize>,
    /// The Workers whose start or resume landed, each with the poll count it landed at.
    landed: BTreeMap<ItemId, u64>,
    /// The Workers the last agents poll read busy.
    busy: BTreeSet<ItemId>,
    /// How many polls of this machine were told.
    polls: u64,
    /// The tickets of the builds waiting, in their turn.
    build_queue: BTreeSet<u64>,
    /// The tickets of the calls waiting, in their turn.
    call_queue: BTreeSet<u64>,
}

impl Default for Machine {
    fn default() -> Self {
        Self {
            builds: AUTO_BUILDS_UNREAD,
            calls: DEFAULT_CALLS_AT_ONCE,
            runs: 0,
            calls_held: 0,
            starting: BTreeMap::new(),
            landed: BTreeMap::new(),
            busy: BTreeSet::new(),
            polls: 0,
            build_queue: BTreeSet::new(),
            call_queue: BTreeSet::new(),
        }
    }
}

impl Machine {
    /// Whether `item`'s Worker already counts (a lease, a landing or a busy read).
    fn counts(&self, item: &ItemId) -> bool {
        self.starting.contains_key(item)
            || self.landed.contains_key(item)
            || self.busy.contains(item)
    }

    /// The build places in use: the runs, and each Worker once.
    fn builds_in_use(&self) -> usize {
        let workers: BTreeSet<&ItemId> = self
            .starting
            .keys()
            .chain(self.landed.keys())
            .chain(self.busy.iter())
            .collect();
        self.runs + workers.len()
    }

    /// The queue of `kind`.
    fn queue(&mut self, kind: Kind) -> &mut BTreeSet<u64> {
        match kind {
            Kind::Build => &mut self.build_queue,
            Kind::Call => &mut self.call_queue,
        }
    }

    /// Takes a place of `kind` for `lease` (none for a call) when ticket `ticket` is first in
    /// its queue and a place is free, or the Worker already counts; whether it took one.
    fn take(&mut self, kind: Kind, lease: Option<&Lease>, ticket: u64) -> bool {
        if let Some(Lease::Worker(item)) = lease
            && self.counts(item)
        {
            *self.starting.entry(item.clone()).or_default() += 1;
            self.build_queue.remove(&ticket);
            return true;
        }
        let first = self
            .queue(kind)
            .first()
            .is_none_or(|first| *first == ticket);
        let free = match kind {
            Kind::Build => self.builds_in_use() < usize::from(self.builds),
            Kind::Call => self.calls_held < usize::from(self.calls),
        };
        if !(first && free) {
            return false;
        }
        self.queue(kind).remove(&ticket);
        match (kind, lease) {
            (Kind::Build, Some(Lease::Worker(item))) => {
                *self.starting.entry(item.clone()).or_default() += 1;
            }
            (Kind::Build, _) => self.runs += 1,
            (Kind::Call, _) => self.calls_held += 1,
        }
        true
    }

    /// Gives back a place of `kind` held for `lease`: a Worker's that `landed` stays as a
    /// landing until the polls read it.
    fn give_back(&mut self, kind: Kind, lease: Option<&Lease>, landed: bool) {
        match (kind, lease) {
            (Kind::Build, Some(Lease::Worker(item))) => {
                if let Some(count) = self.starting.get_mut(item) {
                    *count -= 1;
                    if *count == 0 {
                        self.starting.remove(item);
                    }
                }
                if landed {
                    self.landed.insert(item.clone(), self.polls);
                }
            }
            (Kind::Build, _) => self.runs = self.runs.saturating_sub(1),
            (Kind::Call, _) => self.calls_held = self.calls_held.saturating_sub(1),
        }
    }
}

/// The machines' places, shared by the executor's work and the agents poll. Cheap to clone.
#[derive(Clone)]
pub(crate) struct Places {
    machines: Arc<Mutex<BTreeMap<HostName, Machine>>>,
    /// Raised at each change that may free a place: a waiter looks again.
    changed: Arc<watch::Sender<u64>>,
    /// The next ticket.
    tickets: Arc<Mutex<u64>>,
}

impl Default for Places {
    fn default() -> Self {
        Self {
            machines: Arc::default(),
            changed: Arc::new(watch::channel(0).0),
            tickets: Arc::default(),
        }
    }
}

impl Places {
    /// Sets machine `host`'s limits: `builds` build places and `calls` model places. A lower
    /// limit stops nothing; a higher one lets waiting work go.
    pub(super) fn limits(&self, host: Option<&HostName>, builds: u8, calls: u8) {
        let Some(host) = host else {
            return;
        };
        let changed = {
            let mut machines = lock(&self.machines);
            let machine = machines.entry(host.clone()).or_default();
            let changed = (machine.builds, machine.calls) != (builds, calls);
            machine.builds = builds;
            machine.calls = calls;
            changed
        };
        if changed {
            self.wake();
        }
    }

    /// The agents poll read machine `host`'s followed Workers `read`: `busy` run a turn now.
    /// Each busy one holds a build place; one read idle or gone gives back the place its start
    /// or resume kept. A landing the poll did not read (its Worker not followed yet when the
    /// poll began) is kept through this poll, and given back at the next.
    pub(super) fn busy_workers(
        &self,
        host: Option<&HostName>,
        read: &BTreeSet<ItemId>,
        busy: BTreeSet<ItemId>,
    ) {
        let Some(host) = host else {
            return;
        };
        {
            let mut machines = lock(&self.machines);
            let machine = machines.entry(host.clone()).or_default();
            machine.polls += 1;
            let polls = machine.polls;
            machine.landed.retain(|item, at| {
                !busy.contains(item) && !read.contains(item) && polls <= *at + 1
            });
            machine.busy = busy;
        }
        self.wake();
    }

    /// The agents poll follows no Worker any more: no Worker holds a build place by a busy
    /// read or a landing (one that lands later is read when its Worker is followed).
    pub(super) fn no_workers(&self) {
        {
            let mut machines = lock(&self.machines);
            for machine in machines.values_mut() {
                machine.busy.clear();
                machine.landed.clear();
            }
        }
        self.wake();
    }

    /// The machines whose Workers hold a build place by a busy read or a landing: the agents
    /// poll tells each with no followed Worker that none is busy.
    pub(super) fn worker_hosts(&self) -> Vec<HostName> {
        lock(&self.machines)
            .iter()
            .filter(|(_, machine)| !machine.busy.is_empty() || !machine.landed.is_empty())
            .map(|(host, _)| host.clone())
            .collect()
    }

    /// A build place on machine `host` for `lease`, waited for in its turn while every place is
    /// in use; `waits(true)` once when it must wait, `waits(false)` once it has it.
    pub(super) async fn build(
        &self,
        host: Option<&HostName>,
        lease: Lease,
        waits: impl Fn(bool),
    ) -> Place {
        self.take(host, Kind::Build, Some(lease), waits).await
    }

    /// A model place on machine `host` for a one-shot model call, waited for in its turn while
    /// every place is in use; `waits(true)` once when it must wait, `waits(false)` once it has
    /// it.
    pub(super) async fn call(&self, host: Option<&HostName>, waits: impl Fn(bool)) -> Place {
        self.take(host, Kind::Call, None, waits).await
    }

    /// [`Places::build`] and [`Places::call`]'s wait.
    async fn take(
        &self,
        host: Option<&HostName>,
        kind: Kind,
        lease: Option<Lease>,
        waits: impl Fn(bool),
    ) -> Place {
        let Some(host) = host else {
            return Place {
                places: self.clone(),
                held: None,
                landed: false,
            };
        };
        let ticket = {
            let mut tickets = lock(&self.tickets);
            *tickets += 1;
            *tickets
        };
        // In the queue before the first look, so a later ticket never passes it.
        lock(&self.machines)
            .entry(host.clone())
            .or_default()
            .queue(kind)
            .insert(ticket);
        let queued = Queued {
            places: self,
            host,
            kind,
            ticket,
        };
        let mut changed = self.changed.subscribe();
        let mut said = false;
        loop {
            let took = lock(&self.machines).entry(host.clone()).or_default().take(
                kind,
                lease.as_ref(),
                ticket,
            );
            if took {
                std::mem::forget(queued);
                if said {
                    tracing::info!(%host, ?kind, "a place freed: the work goes on");
                    waits(false);
                }
                // The next in turn may go too (a Worker that already counted takes none).
                self.wake();
                return Place {
                    places: self.clone(),
                    held: Some((host.clone(), kind, lease)),
                    landed: false,
                };
            }
            if !said {
                tracing::info!(%host, ?kind, ?lease, "every place is in use: the work waits");
                waits(true);
                said = true;
            }
            // The sender lives as long as `self`.
            if changed.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }

    /// Tells every waiter to look again.
    fn wake(&self) {
        self.changed
            .send_modify(|count| *count = count.wrapping_add(1));
    }
}

/// A ticket in its machine's queue while its work waits: dropped (the work given up), it
/// leaves the queue so the next goes.
struct Queued<'a> {
    places: &'a Places,
    host: &'a HostName,
    kind: Kind,
    ticket: u64,
}

impl Drop for Queued<'_> {
    fn drop(&mut self) {
        if let Some(machine) = lock(&self.places.machines).get_mut(self.host) {
            machine.queue(self.kind).remove(&self.ticket);
        }
        self.places.wake();
    }
}

/// A place held: given back when dropped.
pub(super) struct Place {
    places: Places,
    /// The machine, kind and lease; none for work of no known machine.
    held: Option<(HostName, Kind, Option<Lease>)>,
    /// A Worker's start or resume that landed: its place stays until the polls read it.
    landed: bool,
}

impl Place {
    /// The Worker's start or resume this place was taken for landed: its build place stays
    /// until the agents poll reads the session idle or gone.
    pub(super) fn landed(mut self) {
        self.landed = true;
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let Some((host, kind, lease)) = self.held.take() else {
            return;
        };
        if let Some(machine) = lock(&self.places.machines).get_mut(&host) {
            machine.give_back(kind, lease.as_ref(), self.landed);
        }
        self.places.wake();
    }
}

/// What the executor's work waits on for a place (bounded resources): the [`Places`], each
/// machine's limits read fresh from its settings and its last room read before each wait, and
/// where the waits are told (the executor turns each into `EngineMessage::Waits`, in order).
#[derive(Clone)]
pub(super) struct PlaceGate {
    places: Places,
    hosts: HostTokens,
    room: RoomGate,
    told: mpsc::UnboundedSender<Told>,
}

/// A wait of Items the executor tells the actor, in the order said: the Items, what they wait
/// for (none: no more), and, when the sender must know the actor was told, where to say so.
pub(super) struct Told {
    /// The Items.
    pub(super) items: Vec<ItemId>,
    /// What they wait for; none: they go on.
    pub(super) wait: Option<StartWait>,
    /// Answered once the actor was told every Item's wait (the gate's clear before a room read).
    pub(super) done: Option<oneshot::Sender<()>>,
}

impl PlaceGate {
    /// A gate over `places`, its limits from `hosts`' settings and `room`'s reads, its waits
    /// told through `told`.
    pub(super) fn new(
        places: Places,
        hosts: HostTokens,
        room: RoomGate,
        told: mpsc::UnboundedSender<Told>,
    ) -> Self {
        Self {
            places,
            hosts,
            room,
            told,
        }
    }

    /// Sets each machine's limits from its settings and its last room read: Auto is its memory
    /// over 4 GiB, 2 while its memory is not read (`HostSettings::builds_at_once_with`).
    pub(super) fn refresh(&self) {
        for (host, settings) in self.hosts.settings() {
            let memory = self.room.memory_total(&host);
            self.places.limits(
                Some(&host),
                settings.builds_at_once_with(memory),
                settings.calls_at_once,
            );
        }
    }

    /// The machine `repo`'s work runs on: the Item's machine `host`, else the first that holds
    /// the clone, as the work picks it (`rating_host_on`); none when no machine holds it.
    pub(super) fn machine_of(&self, repo: &RepoName, host: Option<&HostName>) -> Option<HostName> {
        host.cloned()
            .or_else(|| machine(self.hosts.rating_host_on(repo, None)))
    }

    /// The machine `repo`'s call under the Tie `tie` runs on (a setup read, an issue draft), as
    /// the call picks it (`rating_host_tied`).
    pub(super) fn tied_machine(&self, repo: &RepoName, tie: &MachineTie) -> Option<HostName> {
        machine(self.hosts.rating_host_tied(repo, tie))
    }

    /// A build place on `host` for `lease`, Items `items` told BUILD PLACE while it waits. A
    /// build that waited reads the room again once it holds its place and waits for room there,
    /// still holding it (fix round 1, I2): its BUILD PLACE is cleared, and the actor told, first.
    pub(super) async fn build(
        &self,
        host: Option<&HostName>,
        lease: Lease,
        items: Vec<ItemId>,
    ) -> Place {
        self.refresh();
        let waited = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let waits = {
            let (told, items, waited) = (self.told.clone(), items.clone(), Arc::clone(&waited));
            // Only the wait is said here: its clear is said below, in order before the room's.
            move |waits: bool| {
                if waits {
                    waited.store(true, std::sync::atomic::Ordering::SeqCst);
                    let _ = told.send(Told {
                        items: items.clone(),
                        wait: Some(StartWait::BuildPlace),
                        done: None,
                    });
                }
            }
        };
        let place = self.places.build(host, lease, waits).await;
        if waited.load(std::sync::atomic::Ordering::SeqCst) {
            let (done, told) = oneshot::channel();
            let clear = Told {
                items: items.clone(),
                wait: None,
                done: Some(done),
            };
            // The executor gone: the engine is ending, and nothing waits for the answer.
            if self.told.send(clear).is_ok() {
                let _ = told.await;
            }
            self.room.wait(host, &items).await;
        }
        place
    }

    /// Tells the actor that `items` wait no more, in order after every wait this gate told: a
    /// wait dropped before it ended (a start taken back while it waited, final review I8) leaves
    /// no BUILD PLACE, DISK FULL or LOW MEMORY behind.
    pub(super) fn clear(&self, items: Vec<ItemId>) {
        // The executor gone: the engine is ending.
        let _ = self.told.send(Told {
            items,
            wait: None,
            done: None,
        });
    }

    /// A model place on `host`, Items `items` told MODEL PLACE while it waits.
    pub(super) async fn call(&self, host: Option<&HostName>, items: Vec<ItemId>) -> Place {
        self.refresh();
        let told = self.told.clone();
        let waits = move |waits: bool| {
            // The executor gone: the engine is ending.
            let _ = told.send(Told {
                items: items.clone(),
                wait: waits.then_some(StartWait::CallPlace),
                done: None,
            });
        };
        self.places.call(host, waits).await
    }

    /// A model place on `host` for a call of no Item (a setup read, an issue draft): `says`
    /// hears the machine it waits on while it waits (the HUD's MODEL PLACE), then none.
    pub(super) async fn call_for(
        &self,
        host: Option<&HostName>,
        says: impl Fn(Option<HostName>) + Send + 'static,
    ) -> Place {
        self.refresh();
        let on = host.cloned();
        self.places
            .call(host, move |waits: bool| says(on.clone().filter(|_| waits)))
            .await
    }
}

/// The machine a pick names: the one up, or down (the work waits for it there).
fn machine(pick: RatingHost) -> Option<HostName> {
    match pick {
        RatingHost::Ready { host, .. } | RatingHost::Down { host } => Some(host),
        RatingHost::Unfit { .. } | RatingHost::NoClone => None,
    }
}

/// Sets each machine's limits every [`room::OFTEN`] until the executor ends, so a limit raised
/// in Settings, or a first room read that sets Auto, lets waiting work go without new work.
pub(super) async fn follow(gate: PlaceGate) {
    let mut tick = tokio::time::interval(room::OFTEN);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        gate.refresh();
    }
}

/// A lock that a panic while it was held left whole.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use super::*;

    fn host() -> HostName {
        HostName::new("build-box").unwrap()
    }

    fn item(id: &str) -> ItemId {
        ItemId::new(id).unwrap()
    }

    /// An agents poll of the machine that read `read` and found `busy` running a turn.
    fn poll(places: &Places, read: &[&str], busy: &[&str]) {
        places.busy_workers(
            Some(&host()),
            &read.iter().map(|id| item(id)).collect(),
            busy.iter().map(|id| item(id)).collect(),
        );
    }

    /// What a `waits` heard, in order.
    #[derive(Clone, Default)]
    struct Heard(Arc<Mutex<Vec<bool>>>);

    impl Heard {
        fn waits(&self) -> impl Fn(bool) + use<> {
            let heard = Arc::clone(&self.0);
            move |waits| lock(&heard).push(waits)
        }

        fn all(&self) -> Vec<bool> {
            lock(&self.0).clone()
        }
    }

    /// Lets every task that can go go.
    async fn settle() {
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
    }

    /// Ten checks on one machine with two build places: never more than two run at once, and
    /// all ten run.
    #[tokio::test(start_paused = true)]
    async fn ten_checks_on_one_host_never_pass_the_build_limit() {
        let places = Places::default();
        places.limits(Some(&host()), 2, 4);
        let running = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let done = Arc::new(AtomicUsize::new(0));
        let mut tasks = tokio::task::JoinSet::new();
        for k in 0..10 {
            let (places, running, most, done) = (
                places.clone(),
                Arc::clone(&running),
                Arc::clone(&most),
                Arc::clone(&done),
            );
            tasks.spawn(async move {
                let _place = places
                    .build(Some(&host()), Lease::Run(format!("checks {k}")), |_| {})
                    .await;
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                most.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(100 + 10 * k)).await;
                running.fetch_sub(1, Ordering::SeqCst);
                done.fetch_add(1, Ordering::SeqCst);
            });
        }
        while tasks.join_next().await.is_some() {}
        assert_eq!(most.load(Ordering::SeqCst), 2);
        assert_eq!(done.load(Ordering::SeqCst), 10);
    }

    /// A busy Worker holds a build place: with one place, a check waits while the poll reads
    /// the Worker busy, and goes once a poll reads it idle. A Worker's start that landed keeps
    /// its place through the first poll after it, which may not follow it yet.
    #[tokio::test(start_paused = true)]
    async fn a_busy_worker_holds_a_build_place() {
        let places = Places::default();
        places.limits(Some(&host()), 1, 4);
        let start = places
            .build(Some(&host()), Lease::Worker(item("acme-demo-1")), |_| {})
            .await;
        start.landed();
        // The first poll after the landing does not follow the Worker yet: it keeps its place.
        poll(&places, &[], &[]);
        let heard = Heard::default();
        let check = tokio::spawn({
            let (places, waits) = (places.clone(), heard.waits());
            async move {
                places
                    .build(Some(&host()), Lease::Run("checks".to_owned()), waits)
                    .await
            }
        });
        settle().await;
        assert!(!check.is_finished());
        // The next poll reads it busy: it holds its place.
        poll(&places, &["acme-demo-1"], &["acme-demo-1"]);
        settle().await;
        assert!(!check.is_finished());
        assert_eq!(heard.all(), vec![true], "said once");
        // A poll reads it idle: the check goes.
        poll(&places, &["acme-demo-1"], &[]);
        settle().await;
        assert!(check.is_finished());
        assert_eq!(heard.all(), vec![true, false]);
        drop(check.await.unwrap());
        // A start the next poll reads idle (its turn ended) gives its place back at that poll.
        let start = places
            .build(Some(&host()), Lease::Worker(item("acme-demo-2")), |_| {})
            .await;
        start.landed();
        poll(&places, &["acme-demo-2"], &[]);
        let free = places
            .build(Some(&host()), Lease::Run("checks".to_owned()), |_| {
                panic!("no wait")
            })
            .await;
        drop(free);
        // A resume of a Worker that holds a place takes none more.
        poll(&places, &["acme-demo-1"], &["acme-demo-1"]);
        let resume = places
            .build(Some(&host()), Lease::Worker(item("acme-demo-1")), |_| {
                panic!("no wait")
            })
            .await;
        drop(resume);
    }

    /// A model call waits with its named wait while every model place is in use, and says
    /// when it goes; builds take no model place.
    #[tokio::test(start_paused = true)]
    async fn a_call_waits_with_a_named_wait() {
        let places = Places::default();
        places.limits(Some(&host()), 1, 1);
        let _build = places
            .build(Some(&host()), Lease::Run("checks".to_owned()), |_| {})
            .await;
        let first = places.call(Some(&host()), |_| panic!("no wait")).await;
        let heard = Heard::default();
        let second = tokio::spawn({
            let (places, waits) = (places.clone(), heard.waits());
            async move { places.call(Some(&host()), waits).await }
        });
        settle().await;
        assert!(!second.is_finished());
        assert_eq!(heard.all(), vec![true]);
        drop(first);
        settle().await;
        assert!(second.is_finished());
        assert_eq!(heard.all(), vec![true, false]);
        // A raised limit lets a waiting call go at once; work of no machine waits for none.
        let _second = second.await.unwrap();
        let third = tokio::spawn({
            let places = places.clone();
            async move { places.call(Some(&host()), |_| {}).await }
        });
        settle().await;
        assert!(!third.is_finished());
        places.limits(Some(&host()), 1, 2);
        settle().await;
        assert!(third.is_finished());
        let _none = places.call(None, |_| panic!("no wait")).await;
    }

    /// Review Focus 5: after a restart the places start empty and are rebuilt from the busy
    /// Workers: the followed Workers count until the first poll, which then reads which run;
    /// a resume of a busy Worker counts it once, and a run waiting loses no turn.
    #[tokio::test(start_paused = true)]
    async fn places_are_rebuilt_from_the_busy_workers_after_a_restart() {
        let places = Places::default();
        places.limits(Some(&host()), 2, 4);
        // The executor's start: the followed Workers count as busy until the first poll.
        poll(
            &places,
            &["acme-demo-1", "acme-demo-2"],
            &["acme-demo-1", "acme-demo-2"],
        );
        let heard = Heard::default();
        let check = tokio::spawn({
            let (places, waits) = (places.clone(), heard.waits());
            async move {
                places
                    .build(Some(&host()), Lease::Run("checks".to_owned()), waits)
                    .await
            }
        });
        settle().await;
        assert!(!check.is_finished(), "two busy Workers fill two places");
        // The first poll: only #1 runs a turn.
        poll(&places, &["acme-demo-1", "acme-demo-2"], &["acme-demo-1"]);
        settle().await;
        assert!(check.is_finished());
        let _check = check.await.unwrap();
        // #1's resume counts it once: the two places are #1 and the check, nothing more.
        let resume = places
            .build(Some(&host()), Lease::Worker(item("acme-demo-1")), |_| {
                panic!("no wait")
            })
            .await;
        let third = tokio::spawn({
            let places = places.clone();
            async move {
                places
                    .build(Some(&host()), Lease::Run("own command".to_owned()), |_| {})
                    .await
            }
        });
        settle().await;
        assert!(!third.is_finished(), "no place counted twice, none lost");
        resume.landed();
        // A poll that ran before the resume's commit reads no #1, busy or not: it keeps its
        // place; the next reads it idle and it gives it back.
        poll(&places, &[], &[]);
        settle().await;
        assert!(
            !third.is_finished(),
            "a landed resume keeps its place one poll"
        );
        poll(&places, &["acme-demo-1"], &[]);
        settle().await;
        assert!(third.is_finished());
        assert_eq!(places.worker_hosts(), Vec::<HostName>::new());
        // Once the poll follows no Worker, none holds a place.
        poll(&places, &["acme-demo-1"], &["acme-demo-1"]);
        assert_eq!(places.worker_hosts(), vec![host()]);
        places.no_workers();
        assert_eq!(places.worker_hosts(), Vec::<HostName>::new());
    }

    /// Fix round 1, I2: a build that waited for its place reads the room again once it holds
    /// it. Under the floor it does not run, still holding the place; the HUD hears BUILD PLACE
    /// cleared before LOW MEMORY, so the late clear of the place never hides the room's wait.
    #[tokio::test(start_paused = true)]
    async fn a_build_that_waited_for_its_place_waits_for_room_before_it_runs() {
        use crate::domain::room::{MemoryRoom, Room};
        use crate::stdio::HeardWaits;

        let (results, mut heard) = HeardWaits::new();
        let (events, _events) = mpsc::channel(8);
        let hosts = crate::host::Hosts::with_options(
            Vec::new(),
            events,
            crate::host::HostsOptions::default(),
        );
        let room = RoomGate::new(hosts.tokens(), results.clone());
        // The executor's way to the actor: each wait told in order, then the sender answered.
        let (told, mut telling) = mpsc::unbounded_channel::<Told>();
        tokio::spawn(async move {
            while let Some(Told { items, wait, done }) = telling.recv().await {
                for item in items {
                    results.waits(item, wait).await;
                }
                if let Some(done) = done {
                    let _ = done.send(());
                }
            }
        });
        let places = Places::default();
        places.limits(Some(&host()), 1, 4);
        let gate = PlaceGate::new(places.clone(), hosts.tokens(), room.clone(), told);
        let memory = |available: u64| Room {
            disks: Vec::new(),
            memory: Some(MemoryRoom {
                available,
                total: 16 << 30,
                pressure_high: false,
            }),
        };

        let first = places
            .build(
                Some(&host()),
                Lease::Run("checks of acme-demo-1".to_owned()),
                |_| {},
            )
            .await;
        let second = tokio::spawn({
            let gate = gate.clone();
            async move {
                gate.build(
                    Some(&host()),
                    Lease::Run("checks of acme-demo-2".to_owned()),
                    vec![item("acme-demo-2")],
                )
                .await
            }
        });
        settle().await;
        assert_eq!(
            heard.waits(),
            vec![(item("acme-demo-2"), Some(StartWait::BuildPlace))]
        );

        // The place frees while the machine's memory is under the floor: the build holds the
        // place and waits for room.
        room.seed(&host(), memory(1 << 30));
        drop(first);
        settle().await;
        assert!(
            !second.is_finished(),
            "a build does not run under the floor"
        );
        assert_eq!(
            heard.waits(),
            vec![
                (item("acme-demo-2"), None),
                (item("acme-demo-2"), Some(StartWait::Memory)),
            ]
        );
        assert!(
            tokio::time::timeout(
                Duration::from_millis(1),
                places.build(Some(&host()), Lease::Run("x".to_owned()), |_| {})
            )
            .await
            .is_err(),
            "it keeps its place while it waits for room"
        );

        // The room frees: it runs.
        tokio::time::advance(room::FRESH.saturating_sub(Duration::from_secs(1))).await;
        room.seed(&host(), memory(8 << 30));
        tokio::time::advance(Duration::from_secs(2)).await;
        settle().await;
        assert!(second.is_finished());
        assert_eq!(heard.waits(), vec![(item("acme-demo-2"), None)]);
    }
}
