//! The dispatch rules (spec §1 and §3, "Dispatch"; D18, D24, D27): which `todo` Items start a
//! Worker after the gate's Yes, which wait and why, and what the Run's state is then.
//!
//! Pure: [`dispatch_again`] decides from the state, the inbox (each repository's Setup is read
//! from both, `repo_setup::setup_of`) and the facts the Run read (the ports that listen);
//! the Run's I/O runs each [`Work::Dispatch`] it gives
//! (Task 11). An Item it starts gets its Worker at once, `working` with its port (a free one of
//! `ResolvedSetup::worker_ports` when the Setup runs a dev server, the whole repository's or a
//! Part's, issue #7) and no id yet, so a later commit counts it under the agents at once and
//! never starts it twice; the start's
//! own result fills in the rest. An issue Item's first start takes its claim in the same patch
//! (spec §9.1, [`Work::Claim`] while [`super::claim::due`] and step 4's verdict runs, P4 Task 3:
//! switched off, `skipped Claim on the board: <why>`), its flow step `Claim` until the
//! claim's outcome lands, else `Implement`. A start in a repository whose clone waits for its
//! trust entry (`run.trusting`) is held for it, the last hold it meets, and the commit that
//! first holds one sends that repository's write ([`trust_writes`], final review 1).
//!
//! User-flow P3 Task 4a: a start card's row may choose an Item's first Tier and machine
//! (`Item.startOn`, D14): [`start_cell`] reads its Tier first, and the start's fill its machine.
//! [`starts_now`] is the dispatch's answer for a card's rows if the user pressed Start now
//! (Ruling R22, `StartRow.startsNow`).
//!
//! User-flow P3 Task 7: a start needs a free agent place on a machine that holds its clone
//! (`HostSettings.agents_at_once`, [`Held::Machine`]; issue #35: the one limit, a batch has none
//! of its own), counted on the whole workspace, never per
//! view ([`Places`]: the machines, their clones and the whole state). Sessions count (a Worker, the
//! planner, the design Agent, the Research and the Brainstorm session) while `working` and not read idle
//! (issue #132: [`Places::idle`], the agents poll's read, the HUD's rule); a one-shot call does not, and a machine
//! that went down frees no place until its agents are known gone. [`place`] picks the machine: the
//! Item's own (`Item::machine`: its last Worker's, or its start card's choice), else the first up
//! and free one. The start writes it on the Worker when it is sent (`Worker.host`, D7), so every
//! later step runs there; [`went_down_before_the_start`] is the D7 line the snapshot shows while it
//! is down.
//!
//! User-flow P5 Task 2: only a ticked machine ("agents may run here", D4) on the workspace's one
//! GitHub account (D5) takes a start. A clone found only on unticked machines, or an Item whose own
//! machine is unticked, is [`Held::Unticked`] (`unticked`). While two ticked machines' GitHub
//! logins disagree (P5-C7), every start waits, on every machine, with [`Held::Accounts`]'s one line
//! naming the logins (`otherAccount`); one account again lifts it.
//!
//! User-flow P3 Task 7b: the usage rules (D16, `UsageRules`) are the window rule's thresholds
//! ([`window_room`]): above `askAbove` of the week every start asks the Usage card, above
//! `holdAbove` of either window starts wait with no card ([`Held::Usage`]; each strictly above,
//! Ruling R44). Issue #96: above `holdNewAbove` of the five hours an Item that never started
//! waits with no card ([`Held::NewWork`], `routing::holds_new_work`), so the usage that is left
//! goes to the work already on its way to a PR. Issue #96, the token budget: a start that begins
//! a step ([`start_step`]) waits, as [`Held::Usage`] at the threshold `100 - cost`, while the five
//! hours are above it and the step's typical cost would pass the limit
//! (`token_budget::holds_start`; no estimate, no hold). Why a start waits is a
//! [`StartWait`] ([`Held::wait`], Ruling R34): a start card's rows ([`starts_now`]) and "What
//! holds work now" ([`holds_now`], Ruling R43, the snapshot's `holds` and `itemViews[id].waits`).
//!
//! Bounded resources (Task 9): a machine whose room is under a floor (`Machine.low`,
//! `room::low`) takes no new start: [`place`] skips it, and a start that only such a machine
//! could take is [`Held::Room`] (`waits for free disk on <machine>`, `waits for free memory on
//! <machine>`; the HUD's DISK FULL and LOW MEMORY). A Worker that runs is never stopped; once the
//! machine's room is above the floors again, the next dispatch starts the held Item.

use std::collections::{BTreeMap, BTreeSet};

use super::HudState;
use super::asked::ask;
use super::board::{self, CloneCandidate};
use super::brainstorm;
use super::claim::{self, BesideOthers};
use super::cli_agent::CliAgent;
use super::design::{self, DESIGN_WAITS_FOR_GATE, Route};
use super::flow;
use super::flow_step::{BuiltInStep, FlowStep};
use super::guard;
use super::hold::{self, answered};
use super::host::{ACCOUNTS_DISAGREE, HostName, Machine, machines_disagree};
use super::ids::QuestionId;
use super::ids::{InboxId, ItemId, RepoName, Timestamp};
use super::inbox::{InboxDoc, UsageRules};
use super::item::{Class, Item, ItemNumber, Worker, WorkerState, has_live_worker};
use super::park::parked;
use super::plan_files;
use super::planner::{self, PlanStep};
use super::question::{Question, StartWait};
use super::rating::Design;
use super::repo_asks::waits_on_repo;
use super::repo_settings::bounds_of;
use super::repo_setup::{
    MachineTie, ResolvedSetup, all_clones_on, is_confirmed, setup_of, tied_machines,
};
use super::research::{RESEARCH_WAITS_FOR_GATE, has_report, is_research, waits_on_read};
use super::room::Low;
use super::routing::{
    self, Bounds, CardKind, Effort, ModelClass, RoutingEvent, RoutingLine, Tier, UsageReading,
    WindowStep,
};
use super::rules::Work;
use super::rules::pause::PAUSED_LEAD;
use super::start_card;
use super::step_strip::enter_step;
use super::token_budget;
use super::worker::{Role, StartKind, WorkerName};
use super::workspace::{BatchState, HoldLine, Workspace};

/// The `next` of an Item that waits for an answer to one of its Questions, or to a
/// Question of its repository (the trust `confirm`, the reviewer `choice`).
pub(crate) const WAITS_FOR_ANSWER: &str = "waits for your answer";

/// The `next` of an Item whose repository's trust entry the engine is writing (spec §9.1,
/// `run.trusting`, [`Held::Trusting`]): no card is open, so it is not [`WAITS_FOR_ANSWER`].
pub(crate) const WRITES_THE_TRUST: &str = "writes the trust entry";

/// The `next` of an Item whose repository's Setup is not confirmed (user-flow spec §10 rule 2,
/// [`Held::Setup`]): its setup card waits for Looks right, or its read is still running.
pub(crate) const WAITS_FOR_THE_SETUP: &str = "waits for the repository's setup";

/// The lead of the `next` of an Item held for a free agent place on its machine
/// ([`Held::Machine`]): the machine's name follows.
pub(crate) const WAITS_FOR_A_PLACE_ON: &str = "waits for a free agent place on ";

/// The lead of the `next` of an Item held for its machine's free disk ([`Held::Room`] with
/// [`Low::Disk`]): the machine's name follows. `fixtures/hud-lines.json`'s `waitsForDisk`.
pub(crate) const WAITS_FOR_DISK_ON: &str = "waits for free disk on ";

/// The lead of the `next` of an Item held for its machine's free memory ([`Held::Room`] with
/// [`Low::Memory`]): the machine's name follows. `fixtures/hud-lines.json`'s `waitsForMemory`.
pub(crate) const WAITS_FOR_MEMORY_ON: &str = "waits for free memory on ";

/// The lead of the line of an Item whose build waits for a build place on its machine
/// (bounded resources, a live wait of the executor, `work::places`): the machine's name
/// follows. `fixtures/hud-lines.json`'s `waitsForABuildPlaceOn`.
pub(crate) const WAITS_FOR_A_BUILD_PLACE_ON: &str = "waits for a build place on ";

/// The lead of the line of an Item whose model call waits for a model place on its machine
/// (bounded resources, a live wait of the executor, `work::places`): the machine's name
/// follows. `fixtures/hud-lines.json`'s `waitsForAModelPlaceOn`.
pub(crate) const WAITS_FOR_A_MODEL_PLACE_ON: &str = "waits for a model place on ";

/// What a start waits for on `machine` while its room is under a floor ([`Held::Room`]'s
/// `next`): its [`StartWait`] (`disk` or `memory`) and the line.
#[must_use]
pub(crate) fn room_wait(machine: &HostName, low: &Low) -> (StartWait, String) {
    let lead = match low {
        Low::Disk { .. } => WAITS_FOR_DISK_ON,
        Low::Memory { .. } => WAITS_FOR_MEMORY_ON,
    };
    (low.wait(), format!("{lead}{machine}"))
}

/// The line "What holds work now" shows for Item `item`'s one-shot work that the executor
/// holds with `wait` (bounded resources: its checks, an own command, an automated QA run, a dev
/// server's or an agent's start or resume, a model call, `Live.waits`): its machine's room
/// line, as [`Held::Room`]'s, or its machine's build or model place line. None for a wait the
/// executor never holds.
#[must_use]
pub(crate) fn live_hold(item: &Item, wait: StartWait) -> Option<String> {
    let lead = match wait {
        StartWait::Disk => WAITS_FOR_DISK_ON,
        StartWait::Memory => WAITS_FOR_MEMORY_ON,
        StartWait::BuildPlace => WAITS_FOR_A_BUILD_PLACE_ON,
        StartWait::CallPlace => WAITS_FOR_A_MODEL_PLACE_ON,
        _ => return None,
    };
    Some(item.machine().map_or_else(
        || lead.trim_end().trim_end_matches(" on").to_owned(),
        |machine| format!("{lead}{machine}"),
    ))
}

/// The [`StartWait`] of `line` when it is [`Held::Room`]'s `next`, with the machine it names.
fn room_line(line: &str) -> Option<(StartWait, &str)> {
    line.strip_prefix(WAITS_FOR_DISK_ON)
        .map(|machine| (StartWait::Disk, machine))
        .or_else(|| {
            line.strip_prefix(WAITS_FOR_MEMORY_ON)
                .map(|machine| (StartWait::Memory, machine))
        })
}

/// The machines whose room holds an Item's start now (each [`Held::Room`] line of an Item with
/// no live Worker): the room reads read them often, so the Item starts soon after the room
/// frees (`work::room`).
#[must_use]
pub(crate) fn room_holds(state: &HudState) -> BTreeSet<HostName> {
    state
        .items
        .values()
        .filter(|item| !has_live_worker(item))
        .filter_map(|item| room_line(item.next.as_deref()?))
        .filter_map(|(_, machine)| HostName::new(machine).ok())
        .collect()
}

/// The Items whose Worker's start the state still wants: a start in flight (a live Worker with
/// no job id yet, as `rules::land_start` reads it) on an Item that has not ended. A start that
/// waited for room or a build place runs only while its Item is here; a Skip, a Stop, a close's
/// take-back or an end meanwhile takes it out (final review I8, `work::executor`).
#[must_use]
pub(crate) fn starts_wanted(state: &HudState) -> BTreeSet<ItemId> {
    state
        .items
        .iter()
        .filter(|(_, item)| !super::clean_up::ended(item))
        .filter(|(_, item)| {
            item.worker
                .as_ref()
                .is_some_and(|worker| worker.state.is_live() && worker.id.is_none())
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// The lead of the `next` of an Item whose machines may take no agent (user-flow P5): its
/// machine is not ticked ([`Held::Unticked`]).
const MACHINE_WAITS: &str = "waits: ";

/// What follows [`MACHINE_WAITS`] in [`Held::Unticked`]'s line: the machine's name follows.
const AGENTS_MAY_NOT_RUN_ON: &str = "agents may not run on ";

/// Whether `line` is [`Held::Unticked`]'s `next`.
fn is_unticked_line(line: &str) -> bool {
    line.strip_prefix(MACHINE_WAITS)
        .is_some_and(|rest| rest.starts_with(AGENTS_MAY_NOT_RUN_ON))
}

/// [`Held::NoTiedMachine`]'s `next` (D10, P5-R5).
pub(crate) const NO_TIED_MACHINE_UP: &str = "no machine of this repository is up";

/// The lead of [`Held::Cloning`]'s `next`: the machine's name follows.
const WAITS_FOR_ITS_CLONE_ON: &str = "waits for its clone on ";

/// The board's line of an Item whose repository no machine holds (P5-R38, `board::classify`):
/// the lead of [`WAITS_FOR_ITS_CLONE_ON`], before the dispatch names the machine
/// ([`clone_waits`]).
pub(crate) const WAITS_FOR_A_CLONE: &str = "waits for its clone";

/// The lead of [`Held::CloneFailed`]'s `next`: the machine and git's reason follow (P5-R39).
const CLONE_FAILED_ON: &str = "clone failed on ";

/// [`Held::NoMachineToClone`]'s `next`: led by [`WAITS_FOR_A_CLONE`], so the Item reads as one
/// that waits for its clone (re-review 2 M1).
const CLONE_WAITS_FOR_A_MACHINE: &str = "waits for its clone: no machine of this repository is up";

/// Whether `line` is [`Held::Accounts`]'s `next`.
fn is_accounts_line(line: &str) -> bool {
    line.starts_with(ACCOUNTS_DISAGREE)
}

/// Whether `line` is the `next` of an Item held by its machines' tick, the accounts or its
/// Tie ([`Held::Unticked`], [`Held::Accounts`], [`Held::NoTiedMachine`], [`Held::Cloning`]).
fn is_machine_line(line: &str) -> bool {
    is_unticked_line(line) || is_accounts_line(line) || is_clone_line(line)
}

/// Whether `line` is the `next` [`clone_hold`]'s holds write ([`Held::NoTiedMachine`],
/// [`Held::NoMachineToClone`], [`Held::Cloning`], [`Held::CloneFailed`]).
#[must_use]
pub(crate) fn is_clone_line(line: &str) -> bool {
    line == NO_TIED_MACHINE_UP
        || line.starts_with(WAITS_FOR_A_CLONE)
        || line.starts_with(CLONE_FAILED_ON)
}

/// The lead of the line a store written before user-flow P3 Task 7 holds for a start that
/// waited for a free slot: still a hold for room, so a `retry` reads it as one.
const OLD_SLOT_LINE: &str = "waits for a free slot";

/// Whether `line` is the line a store written before issue #35 holds for a start its batch's
/// own agents at once held ("waits: <batch> runs <n> agents at once", "1 agent at once" for
/// one): still a hold for an agent place, as [`OLD_SLOT_LINE`] is, until the next dispatch
/// writes the machine's.
fn is_old_batch_line(line: &str) -> bool {
    line.starts_with("waits: ")
        && (line.ends_with(" agents at once") || line.ends_with(" agent at once"))
}

/// Whether `line` is the `next` of a start held for a free agent place: on its machine
/// ([`Held::Machine`]), or an old store's slot or batch line.
#[must_use]
pub(crate) fn is_place_line(line: &str) -> bool {
    line.starts_with(WAITS_FOR_A_PLACE_ON)
        || line.starts_with(OLD_SLOT_LINE)
        || is_old_batch_line(line)
}

/// The `next` of an Item whose start was sent to `machine` and whose row had not shown when the
/// machine went down (D7): the HUD's MACHINE DOWN · STARTING panel line.
#[must_use]
pub(crate) fn went_down_before_the_start(machine: &HostName) -> String {
    format!(
        "{machine} went down before the agent started. Jarvis starts it again when the machine is back."
    )
}

/// The `next` of an Item whose Setup runs a dev server while no Worker port is free.
pub(crate) const WAITS_FOR_PORT: &str = "waits for a free port";

/// The `next` of an Item whose start waits for a resumed Run's Board commit (3B-U6, [`Held::Board`]).
pub(crate) const WAITS_FOR_THE_BOARD: &str = "waits for the board to read";

/// The `next` of an Item whose start waits for the user's answer to its window card (spec
/// §8.7, [`Held::WindowCard`]): led by [`WAITS_FOR_ANSWER`]'s words, and its own, so the rules
/// know the card is the window's.
pub(crate) const WAITS_FOR_THE_WINDOW_CARD: &str = "waits for your answer on the usage window";

/// The lead of [`Held::Window`]'s line, [`routing::waits_for_the_window`].
const WAITS_FOR_THE_WINDOW: &str = "waits for the usage window (resets ";

/// Whether `line` is the `next` of a start the usage window holds: its probe, its card, the
/// card's No until the reset, or the hold rule ([`Held::Usage`], D16).
#[must_use]
pub(crate) fn is_window_line(line: &str) -> bool {
    line == routing::READS_THE_WINDOW
        || line == WAITS_FOR_THE_WINDOW_CARD
        || line.starts_with(WAITS_FOR_THE_WINDOW)
        || routing::is_usage_hold_line(line)
}

/// What [`WAITS_FOR_THE_BOARD`] on a `blocked` Item becomes at the Board commit: an escalation
/// that did not start, which only a `retry` starts.
pub(crate) const BOARD_READ_RETRY: &str = "the board reads again: `retry` starts it";

/// What [`WAITS_FOR_ANSWER`] on a `blocked` Item becomes when its repository's hold ends
/// (`rules::released_reads`, Ruling 3C-P14): a start [`Held::Untrusted`] held there, which
/// only a `retry` starts.
pub(crate) const REPO_ANSWERED_RETRY: &str = "the repository's answer came: `retry` starts it";

/// What leads the `next` of an Item whose repository's dev server did not start; the reason
/// follows.
pub(crate) const DEV_SERVER_DOWN: &str = "dev server did not start: ";

/// What ends the `next` of an Item held by its dev server: what the user can do. The Run
/// also reads the server's port again every 15 s, so one started by hand lets them go.
pub(crate) const DEV_SERVER_RETRY: &str = "`retry` tries again";

/// Why a `todo` Item does not start now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Held {
    /// A rating `choice` of it (the design route and pick among them) has no answer.
    Answer,
    /// Its machine runs as many agents as its agents at once (`HostSettings.agentsAtOnce`),
    /// counted on the whole workspace (user-flow P3 Task 7).
    Machine(HostName),
    /// Every machine that holds its clone, or its own machine, is not ticked: agents may not
    /// run there (user-flow P5, D4). The first such machine's name.
    Unticked(HostName),
    /// Its repository's Tie is an `Order` whose machines are all gone, unticked or down (D10,
    /// P5-R5): "no machine of this repository is up". It never falls back to `All`.
    NoTiedMachine,
    /// No machine of its Tie holds its clone, and none that could clone it is up (re-review 2
    /// M1): "waits for its clone: no machine of this repository is up", its own line, so an
    /// Item whose clone exists and whose machines are down never reads as one that waits for a
    /// clone.
    NoMachineToClone,
    /// Its repository is tied to this machine (the first of its Tie that is up), which has no
    /// clone of it yet: Jarvis clones it there (D11).
    Cloning(HostName),
    /// Its clone on the machine failed (P5-R39): "clone failed on <machine>: <reason>"; Try
    /// again (`repo.clone`) clones it again.
    CloneFailed(HostName, String),
    /// Two ticked machines are signed in to GitHub as different logins (P5-C7): every start
    /// waits, with the line that names them (`host::accounts_disagree`).
    Accounts(String),
    /// Its Setup runs a dev server and no Worker port is free.
    Port,
    /// Every machine that is up with a free agent place for it has its room under a floor
    /// (bounded resources, `room::low`): the first such machine and why. A running Worker
    /// goes on; the start waits until the room is above the floors again.
    Room(HostName, Low),
    /// Its repository's Setup is not confirmed (user-flow spec §10 rule 2): every start of it
    /// waits for the setup card's Looks right (`setup_card`); a live Worker goes on.
    Setup,
    /// Its repository's trust `confirm` or an old store's reviewer `choice` holds every start
    /// of it (`repo_asks::waits_on_repo`): the dispatch's, and since Ruling 3C-P14 every other
    /// start's (`commands::restart_room`).
    Untrusted,
    /// The engine writes its repository's trust entry (spec §9.1, `run.trusting`): every
    /// start of it waits for the write, as for [`Held::Untrusted`], with no card open.
    Trusting,
    /// Its repository's dev server did not start, for this reason.
    DevServer(String),
    /// A Research Item whose issue's comments are being read, or did not read (2C-U14): its
    /// `next` says which, and stays.
    ReportRead(String),
    /// An Item at an On Hold step (Plan 2C, Task 9): its `dependsOn` being read, its On Hold
    /// writes in flight, failed or lost (`hold::holds_the_item`): its `next` says which, and
    /// stays.
    OnHoldStep(String),
    /// Its plan runs after another Item of its batch that changes the same files (issue #94,
    /// `plan_files::waits_for`): the line names that Item, whose PR it waits for.
    After(String),
    /// Past the first gate's Yes a gate still decides the Item, or left it out (Plan 3B,
    /// Ruling 3B-P4): [`start_card::held_by_the_gate`]'s line.
    Gate(&'static str),
    /// A Run that was boarded resumed and its Board commit has not landed (3B-U6): it follows
    /// its Workers and PRs, and no Worker starts.
    Board,
    /// The usage window has no fresh reading of the week (spec §8.7): the Run's one probe
    /// call reads it first ([`Work::ReadWindows`]); [`routing::READS_THE_WINDOW`].
    ReadsTheWindow,
    /// The usage window rule asks its card (spec §8.7): `window` is at `percent`, and a start
    /// on `tier` waits for the user's Yes; the card is asked once ([`ask_window_card`]).
    WindowCard {
        /// The week's whole percent used (the ask rule reads the week only, D16).
        percent: u8,
        /// The cell the start would run on.
        tier: Tier,
        /// When the window resets.
        resets: Timestamp,
    },
    /// The window card's No holds the Item until the window resets (`route.windowHeldUntil`),
    /// shown as `resets` ([`routing::resets_text`]).
    Window(String),
    /// The hold rule (D16): a usage window is above this `holdAbove`, so starts wait with
    /// no card ([`routing::usage_holds`]).
    Usage(u8),
    /// The new-work rule (issue #96): the five hours are above this `holdNewAbove`, so an Item
    /// that never started waits with no card ([`routing::new_work_waits`]); started work goes on.
    NewWork(u8),
    /// The write guard is on (U18): the start of Worker (or Agent) `name` is held as one
    /// "would start <name>" line ([`guard::would_start`]), written once since `since` (the
    /// Run's `beganAt`); the Item keeps no Worker and holds no slot. `name` is none only for
    /// an Item whose name is no Worker name (its start would fail).
    Guarded {
        /// The Worker that would start.
        name: Option<WorkerName>,
        /// The Run's `beganAt`.
        since: Option<u64>,
    },
}

impl Held {
    /// Whether `line` is the `next` of an Item held for room: a free agent place ([`is_place_line`])
    /// or [`Held::Board`], what `commands::restart_room` answers. Not [`WAITS_FOR_ANSWER`]
    /// ([`Held::Untrusted`]'s), which an Item's own Question writes too, and a `retry` must not
    /// start over that wait. [`REPO_ANSWERED_RETRY`] is that hold once it ended.
    #[must_use]
    pub(crate) fn for_room(line: &str) -> bool {
        line == routing::READS_THE_WINDOW
            || line.starts_with(WAITS_FOR_THE_WINDOW)
            || routing::is_usage_hold_line(line)
            || line == WAITS_FOR_THE_BOARD
            || line == BOARD_READ_RETRY
            || line == REPO_ANSWERED_RETRY
            || is_place_line(line)
            || is_machine_line(line)
            || room_line(line).is_some()
    }

    /// The Item's `next` while it is held.
    #[must_use]
    pub(crate) fn next(self) -> String {
        match self {
            Self::Answer | Self::Untrusted => WAITS_FOR_ANSWER.to_owned(),
            Self::Trusting => WRITES_THE_TRUST.to_owned(),
            Self::Setup => WAITS_FOR_THE_SETUP.to_owned(),
            Self::Machine(machine) => format!("{WAITS_FOR_A_PLACE_ON}{machine}"),
            Self::Unticked(machine) => format!("{MACHINE_WAITS}{AGENTS_MAY_NOT_RUN_ON}{machine}"),
            Self::NoTiedMachine => NO_TIED_MACHINE_UP.to_owned(),
            Self::NoMachineToClone => CLONE_WAITS_FOR_A_MACHINE.to_owned(),
            Self::Cloning(machine) => format!("{WAITS_FOR_ITS_CLONE_ON}{machine}"),
            Self::CloneFailed(machine, reason) => format!("{CLONE_FAILED_ON}{machine}: {reason}"),
            Self::Port => WAITS_FOR_PORT.to_owned(),
            Self::Room(machine, low) => room_wait(&machine, &low).1,
            Self::DevServer(reason) => format!("{DEV_SERVER_DOWN}{reason}; {DEV_SERVER_RETRY}"),
            Self::ReportRead(line)
            | Self::OnHoldStep(line)
            | Self::Accounts(line)
            | Self::After(line) => line,
            Self::Gate(line) => line.to_owned(),
            Self::Board => WAITS_FOR_THE_BOARD.to_owned(),
            Self::ReadsTheWindow => routing::READS_THE_WINDOW.to_owned(),
            Self::WindowCard { .. } => WAITS_FOR_THE_WINDOW_CARD.to_owned(),
            Self::Window(resets) => routing::waits_for_the_window(&resets),
            Self::Usage(threshold) => routing::usage_holds(threshold),
            Self::NewWork(threshold) => routing::new_work_waits(threshold),
            Self::Guarded { name, .. } => name.as_ref().map_or_else(
                || format!("{}a Worker", guard::WOULD_START),
                guard::would_start,
            ),
        }
    }
}

impl Held {
    /// Why the start waits, as the HUD says it (Ruling R34): the machine's place (`agent`, or
    /// `machineDown` when `places` has the machine down), the tick, the accounts, the Tie's
    /// (`machineDown` with no tied machine up, `cloning` while its clone is made; final review
    /// I2), the usage rules', the Setup's; none for every other hold.
    #[must_use]
    pub(crate) fn wait(&self, places: &Places<'_>) -> Option<StartWait> {
        match self {
            Self::Machine(machine) if places.is_up(machine) => Some(StartWait::Agent),
            // Final review I2, D10: no machine of the Tie up reads as a machine that is down.
            Self::Machine(_) | Self::NoTiedMachine | Self::NoMachineToClone => {
                Some(StartWait::MachineDown)
            }
            Self::Unticked(_) => Some(StartWait::Unticked),
            Self::Accounts(_) => Some(StartWait::OtherAccount),
            Self::Cloning(_) => Some(StartWait::Cloning),
            Self::CloneFailed(..) => Some(StartWait::CloneFailed),
            Self::ReadsTheWindow
            | Self::WindowCard { .. }
            | Self::Window(_)
            | Self::Usage(_)
            | Self::NewWork(_) => Some(StartWait::Usage),
            Self::Setup => Some(StartWait::Setup),
            Self::Room(machine, low) => Some(room_wait(machine, low).0),
            _ => None,
        }
    }

    /// The usage rule's threshold a `usage` wait waits on (Task 7b M1: the engine names it, the
    /// HUD does not guess): the hold rule's for [`Held::Usage`], the ask rule's of `rules` for the
    /// Usage card and its No; none while the probe reads the usage, and for any other hold.
    #[must_use]
    pub(crate) fn usage_above(&self, rules: Option<UsageRules>) -> Option<u8> {
        match self {
            Self::Usage(threshold) | Self::NewWork(threshold) => Some(*threshold),
            Self::WindowCard { .. } | Self::Window(_) => rules?.ask_above,
            _ => None,
        }
    }
}

/// Why a start card's row waits (Ruling R34): its [`StartWait`], and for a `usage` wait the
/// threshold of the rule that holds it ([`Held::usage_above`]; `StartRow.usageAbove`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RowWait {
    /// Why it waits.
    pub wait: StartWait,
    /// The usage rule's threshold, for a `usage` wait the rule decided.
    pub usage_above: Option<u8>,
}

impl From<StartWait> for RowWait {
    fn from(wait: StartWait) -> Self {
        Self {
            wait,
            usage_above: None,
        }
    }
}

/// What holds every start of `repo` while a card does (`waits_on`: [`waits_on_repo`]'s, but the
/// trust write's): [`Held::Untrusted`] while a trust `confirm` or an old store's reviewer
/// `choice` holds it; none when nothing does. The trust write's own hold is [`trust_hold`]'s,
/// the last a start meets (final review 1).
#[must_use]
pub(crate) fn repo_hold(run: &Workspace, waits_on: &BTreeSet<String>, repo: &str) -> Option<Held> {
    (waits_on.contains(repo) && !run.trusting.contains(repo)).then_some(Held::Untrusted)
}

/// [`Held::Trusting`] for a start of `repo` that nothing else holds while its clone waits for
/// its trust entry (`run.trusting`, spec §9.1): the write goes out for it
/// ([`trust_writes`]), so a repository whose Items are left out or held is never written
/// (final review 1).
#[must_use]
pub(crate) fn trust_hold(run: &Workspace, repo: &str) -> Option<Held> {
    run.trusting.contains(repo).then_some(Held::Trusting)
}

/// The clones the Items held for one ask ([`Held::Cloning`]'s line, review I2): one
/// [`Work::CloneRepo`] per repository and machine, at each dispatch. The actor starts a clone
/// once (a second while one runs is the same clone; one that failed waits for Try again).
#[must_use]
pub(crate) fn clone_writes(next: &HudState) -> Vec<Work> {
    let mut work: Vec<Work> = Vec::new();
    for item in next.items.values().filter(|item| !has_live_worker(item)) {
        let Some(host) = item
            .next
            .as_deref()
            .and_then(|line| line.strip_prefix(WAITS_FOR_ITS_CLONE_ON))
            .and_then(|name| HostName::new(name).ok())
        else {
            continue;
        };
        let Some(repo) = item.repo_name() else {
            continue;
        };
        let clone = Work::CloneRepo { repo, host };
        if !work.contains(&clone) {
            work.push(clone);
        }
    }
    work
}

/// The trust writes a commit sends (spec §9.1 "at the first start in a repository", final
/// review 1): one [`Work::Trust`] for each repository in `run.trusting` of `next` that has a
/// start held for its write ([`WRITES_THE_TRUST`], an Item with no live Worker) when `state`,
/// the commit's base, had none; the write is held until then. A Run resumed past its Yes,
/// whose write a restart lost, sends it again from its board step
/// (`repo_asks::repo_read`). None under the write guard: no repository waits there.
#[must_use]
pub(crate) fn trust_writes(
    state: &HudState,
    next: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    places: &Places<'_>,
) -> Vec<Work> {
    // P5-C14: the machine the start that waits for the write lands on ([`place`], under the
    // repository's Tie), so the trust and the start are on one machine; none when no machine
    // is known (the first ticked machine with the clone, as before).
    let host_of = |repo: &RepoName| {
        let tie = setup_of(next, inbox, repo.as_str()).machines.value;
        next.items
            .values()
            .find(|item| {
                item.repo == repo.as_str()
                    && !has_live_worker(item)
                    && item.next.as_deref() == Some(WRITES_THE_TRUST)
            })
            .and_then(|item| place(next, places, (item, &tie), &Taken::default()).ok())
            .flatten()
    };
    next.workspace
        .trusting
        .iter()
        .filter(|repo| holds_a_start_for_trust(next, repo) && !holds_a_start_for_trust(state, repo))
        .filter_map(|repo| RepoName::new(repo.as_str()).ok())
        .map(|repo| Work::Trust {
            host: host_of(&repo),
            repo,
        })
        .collect()
}

/// Whether an Item of `repo` in `state` waits for its repository's trust write.
#[must_use]
pub(crate) fn holds_a_start_for_trust(state: &HudState, repo: &str) -> bool {
    state.items.values().any(|item| {
        item.repo == repo
            && !has_live_worker(item)
            && item.next.as_deref() == Some(WRITES_THE_TRUST)
    })
}

/// What the Run's Worker side last read of the dev servers (Task 15): the Worker ports that
/// listen (the `ports` read before the Run settles, over each dev-server repository's 16 on
/// its host), and the repositories whose dev server did not start, with why. Engine memory
/// only: a relaunch reads them again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PortFacts {
    /// The ports something listens on.
    pub listening: BTreeSet<u16>,
    /// The repositories whose dev server did not start, and why: their Items wait.
    pub down: BTreeMap<RepoName, String>,
}

impl PortFacts {
    /// A `ports` read of the Run: the ports that listen, and `up`, the repositories whose dev
    /// server listens, so none of them is down any more.
    pub(crate) fn learn_read(&mut self, listening: BTreeSet<u16>, up: &[RepoName]) {
        self.listening = listening;
        for repo in up {
            self.down.remove(repo);
        }
    }

    /// A dev server's check of `repo`: its port, or why it did not start.
    pub(crate) fn learn_check(&mut self, repo: &RepoName, outcome: &Result<u16, String>) {
        match outcome {
            Ok(_) => {
                self.down.remove(repo);
            }
            Err(reason) => {
                self.down.insert(repo.clone(), reason.clone());
            }
        }
    }
}

/// What the engine remembers of the usage window's probe (spec §8.7): when the last probe
/// landed and, when it read no week, why. Engine memory only, as [`PortFacts`]: a relaunch
/// probes again once, which costs a cent's tenth.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct WindowFacts {
    /// The last probe that landed: when, and why it read no week (none when it read one).
    probed: Option<(Timestamp, Option<String>)>,
}

/// Why a start goes with no reading after a probe that named no week.
const NO_WEEK_IN_THE_READING: &str = "the probe's reading names no week";

impl WindowFacts {
    /// A probe landed at `at`: `failed` says why it read no week (none when it read one).
    pub(crate) fn learn(&mut self, at: Timestamp, failed: Option<String>) {
        self.probed = Some((at, failed));
    }

    /// Whether a probe landed less than [`routing::WINDOW_FRESH`] before `now`: no other goes
    /// out until then.
    pub(crate) fn probed_recently(&self, now: &Timestamp) -> bool {
        self.probed_at(now).is_some()
    }

    /// The last probe, when it landed less than [`routing::WINDOW_FRESH`] before `now` (the
    /// next is tried that much later): why it read no week, or [`NO_WEEK_IN_THE_READING`].
    fn probed_at(&self, now: &Timestamp) -> Option<String> {
        let (at, failed) = self.probed.as_ref()?;
        let age = now.epoch_millis().saturating_sub(at.epoch_millis());
        let fresh = u128::try_from(age).is_ok_and(|age| age < routing::WINDOW_FRESH.as_millis());
        fresh.then(|| {
            failed
                .clone()
                .unwrap_or_else(|| NO_WEEK_IN_THE_READING.to_owned())
        })
    }
}

/// What the window rule reads at a commit: its clock and the probe's memory. None (the rules'
/// tests that predate the rule, and the write guard, under which no start runs) skips the rule.
#[derive(Debug, Clone, Copy)]
pub(crate) struct WindowCheck<'a> {
    /// The commit's time.
    pub now: &'a Timestamp,
    /// The probe's memory.
    pub facts: &'a WindowFacts,
    /// The user's usage rules (D16, `UsageRules::of_inbox`).
    pub rules: UsageRules,
}

/// The cell a `kind` start of `item` would run on under `bounds` (spec §8.4 to §8.6), as the
/// start's commit will make it (`worker::routes_committed`): an Agent's role cell (one step up
/// once its own Worker escalated); the route's pending start (an escalation, a `retry`'s step,
/// an older store's grant, within the bounds); a taken-over review item's start on its PR's branch
/// its route's cell (the Implement step's); a fix round's new session on its PR's branch the fix cell; a
/// cherry-pick its own `c2/medium`; else the route's next start, or the rated cell clamped and
/// never above `c3/high`. None for an Item with no rating and no route.
#[must_use]
pub(crate) fn start_cell(item: &Item, kind: &StartKind, bounds: &Bounds) -> Option<Tier> {
    if let Some(role) = kind.role() {
        let cell = routing::role_tier(role.routed(), bounds, None);
        let escalated = item
            .worker
            .as_ref()
            .is_some_and(|worker| worker.role == Some(role) && worker.escalated);
        return Some(if escalated {
            routing::agent_escalation(cell, bounds).unwrap_or(cell)
        } else {
            cell
        });
    }
    let route = item.route.as_ref();
    if let Some(route) = route.filter(|route| route.pending().is_some()) {
        return Some(route.next_start(bounds).0);
    }
    let rated = item.rating.as_ref().map(|rating| rating.tier);
    match kind {
        StartKind::CherryPick { .. } => Some(routing::Route::cherry_pick(bounds).current()),
        // A taken-over review item has no rating: its route holds the Implement step's cell
        // the take over set (`rules::take_over`), the fresh-agent rule, not a fix round's.
        StartKind::Branch { .. } if super::flow::taken_over(item) => {
            route.map(|route| routing::limit(route.current(), bounds))
        }
        StartKind::Branch { .. } if item.pr.is_some() => Some(routing::fix_round(
            route.map_or(rated?, routing::Route::rated),
            bounds,
        )),
        _ => route.map(|route| route.next_start(bounds).0).or_else(|| {
            // The Tier a start card's row chose (D14) is the user's: no `c3/high` cap.
            let chosen = item.start_on.as_ref().and_then(|choice| choice.tier);
            if let Some(chosen) = chosen {
                return Some(routing::clamp(chosen, bounds).0);
            }
            let top = Tier::new(ModelClass::C3, Effort::High);
            rated.map(|rated| routing::clamp(rated.min(top), bounds).0)
        }),
    }
}

/// The usage window rule (spec §8.7, the usage rules of D16) before a `--bg` start of `item` on
/// `tier` at `check.now`, the reading `workspace.usage` in `state`: `Ok(None)` it starts;
/// `Ok(Some(why))` it starts with no reading of the week after the probe, its history line
/// [`routing::started_unread`]'s; else what holds it: the hold rule ([`Held::Usage`], no card,
/// whatever a card answered), the card's No until the reset ([`Held::Window`]), the probe first
/// ([`Held::ReadsTheWindow`]), or the Usage card ([`Held::WindowCard`]). A start the Usage
/// card's Yes passed goes past the ask rule.
///
/// # Errors
///
/// What holds the start.
pub(crate) fn window_room(
    state: &HudState,
    (item, kind): (&Item, &StartKind),
    tier: Tier,
    check: WindowCheck<'_>,
) -> Result<Option<String>, Held> {
    let now = check.now;
    let agent = state.workspace.usage.as_ref();
    let reading = agent.map(|agent| UsageReading::of_agent(agent, now));
    // The hold rule binds every start, one a card's Yes passed too (D16: "hold all starts").
    if let WindowStep::Hold { threshold, .. } =
        routing::window(check.rules, reading.as_ref(), now, true)
    {
        return Err(Held::Usage(threshold));
    }
    // Issue #96: near the five-hour limit only the work already started goes on.
    if let Some(threshold) =
        routing::holds_new_work(check.rules, reading.as_ref(), now).filter(|_| never_started(item))
    {
        return Err(Held::NewWork(threshold));
    }
    // Issue #96: the step this start begins costs, as a rule, more than the five hours leave.
    if let Some(threshold) = start_step(kind)
        .and_then(|step| token_budget::holds_start(state, check.rules, reading.as_ref(), now, step))
    {
        return Err(Held::Usage(threshold));
    }
    let route = item.route.as_ref();
    if route.is_some_and(routing::Route::window_passed) {
        return Ok(None);
    }
    if let Some(until) = route
        .and_then(routing::Route::window_held_until)
        .filter(|until| until.epoch_millis() > now.epoch_millis())
    {
        return Err(Held::Window(routing::resets_text(until)));
    }
    let probed = check.facts.probed_at(now);
    match routing::window(check.rules, reading.as_ref(), now, probed.is_some()) {
        WindowStep::Start => Ok(None),
        WindowStep::StartUnread => Ok(probed),
        WindowStep::Probe => Err(Held::ReadsTheWindow),
        WindowStep::Hold { threshold, .. } => Err(Held::Usage(threshold)),
        WindowStep::Ask { percent } => {
            let resets = agent
                .and_then(|agent| agent.seven_day.as_ref())
                .map_or_else(|| held_for_a_while(now), |week| week.resets_at.clone());
            Err(Held::WindowCard {
                percent,
                tier,
                resets,
            })
        }
    }
}

/// The step a `kind` start begins, for the token budget's rule (issue #96): an Agent's own
/// step (Research's investigation, design, plan, Brainstorm's questions) or the Worker's
/// implement step at its first start. A start that goes on inside a step that began (an
/// escalation, a message's branch start, a cherry-pick) begins none.
#[must_use]
pub(crate) fn start_step(kind: &StartKind) -> Option<BuiltInStep> {
    match kind {
        StartKind::First => Some(BuiltInStep::Implement),
        StartKind::Agent { role } => Some(match role {
            Role::Cause => BuiltInStep::Investigate,
            Role::Design => BuiltInStep::Design,
            Role::Plan => BuiltInStep::Plan,
            Role::Brainstorm => BuiltInStep::Questions,
        }),
        StartKind::Escalation { .. } | StartKind::Branch { .. } | StartKind::CherryPick { .. } => {
            None
        }
    }
}

/// Whether `item` never started (issue #96): it keeps no session (a Worker or an Agent such as
/// its planner), no session of its Worker ever landed on its route ([`routing::Route::ran`]: a
/// route the Usage card's answer made does not count), and it has no work plan and no PR. The
/// new-work rule holds only such an Item; an escalation, a retry and the Worker after its plan
/// go on.
fn never_started(item: &Item) -> bool {
    item.worker.is_none()
        && !item.route.as_ref().is_some_and(routing::Route::ran)
        && item.plan.is_none()
        && item.pr.is_none()
}

/// When the window card's No holds an Item to when the reading names no reset: one
/// [`routing::WINDOW_FRESH`] on, after which the rule reads afresh.
#[must_use]
pub(crate) fn held_for_a_while(now: &Timestamp) -> Timestamp {
    let fresh = i64::try_from(routing::WINDOW_FRESH.as_millis()).unwrap_or(i64::MAX);
    Timestamp::from_epoch_millis(now.epoch_millis().saturating_add(fresh))
}

/// Asks Item `id`'s window card for `held` ([`Held::WindowCard`]) into `next` at `now`, once:
/// none while an unanswered window card of the Item is in the state. Its id and the routing
/// line of the card asked.
pub(crate) fn ask_window_card(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    held: &Held,
    now: &Timestamp,
) -> Option<(QuestionId, RoutingLine)> {
    let Held::WindowCard {
        percent,
        tier,
        resets,
    } = held
    else {
        return None;
    };
    if open_window_card(next, inbox, id).is_some() {
        return None;
    }
    let item = next.items.get(id)?;
    let agent = CliAgent::Claude;
    let question = routing::window_question(
        id,
        &who(item),
        *percent,
        &agent.tier_text(*tier),
        &routing::resets_text(resets),
        now,
    );
    let questions = next.questions.clone();
    let qid = ask(
        next,
        &questions,
        inbox,
        &routing::window_prefix(id),
        question,
    )?;
    let line = RoutingEvent::Card {
        item: id.clone(),
        card: CardKind::Window,
        tier: *tier,
        answer: None,
    }
    .at(now);
    Some((qid, line))
}

/// Item `id`'s window card that waits for its answer, if any.
#[must_use]
pub(crate) fn open_window_card(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Option<QuestionId> {
    state
        .questions
        .iter()
        .find(|(qid, question)| {
            routing::is_window_card(qid, question)
                && question.item() == Some(id)
                && !answered(qid, question, inbox)
        })
        .map(|(qid, _)| qid.clone())
}

/// How a card names Item `item`: `#<n>`, or a request Item's `req-<k>`.
#[must_use]
pub(crate) fn who(item: &Item) -> String {
    match &item.n {
        ItemNumber::Int(number) => format!("#{number}"),
        ItemNumber::Text(request) => request.clone(),
    }
}

/// What the Run reads beside the state and the inbox to dispatch: the ports that listen, and
/// the parked Items.
pub(crate) struct DispatchFacts<'a> {
    /// The Items the user parked (`park::parked`).
    pub parked: &'a BTreeSet<ItemId>,
    /// The ports that listen.
    pub ports: &'a PortFacts,
    /// Under the write guard, the commit's clock (U18): each start the dispatch would make
    /// is held as [`Held::Guarded`], its line written then. None without the guard.
    pub guarded: Option<&'a Timestamp>,
    /// The commit's clock: a start enters its step at it (`step_strip::enter_step`).
    pub now: &'a Timestamp,
    /// The usage window rule's clock and memory (spec §8.7); none skips the rule.
    pub window: Option<WindowCheck<'a>>,
    /// The machines and the whole workspace the agents at once count on (P3 Task 7).
    pub places: Places<'a>,
}

/// One Item to start, with the Worker port it takes (none without a dev server, and none for
/// an Agent, 2C-U8) and which start it is: the Item's Worker, or an Agent (D23).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Start {
    /// The Item.
    pub item: ItemId,
    /// Its Worker's dev-server port.
    pub port: Option<u16>,
    /// [`StartKind::First`], or [`StartKind::Agent`] for the Item's cause or design Agent.
    pub kind: StartKind,
    /// The machine it starts on ([`place`]); none when no machine is known to hold its clone.
    pub host: Option<HostName>,
}

/// What [`to_dispatch`] decided.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Dispatching {
    /// The Items to start now, in dispatch order.
    pub start: Vec<Start>,
    /// Every other rated `todo` Item without a live Worker, with why it waits.
    pub held: Vec<(ItemId, Held)>,
}

/// What the agents at once read beside a view (user-flow P3 Task 7): each machine in the
/// user's order (its agents at once and whether it is up), each machine's clones, and the whole
/// workspace while the rules run on one view, so a place is counted on the whole workspace,
/// never per view.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Places<'a> {
    /// The machines, in order.
    pub machines: &'a [Machine],
    /// Each machine's clones, the machines in order.
    pub clones: &'a [CloneCandidate],
    /// The whole state while the rules run on one view; none: the view is the whole state.
    pub whole: Option<&'a HudState>,
    /// The clones that failed and wait for Try again (P5-R39: the actor's `CloneState::Failed`).
    pub failed: &'a [FailedClone],
    /// The Items whose session the engine read idle at two agents polls in a row (issues #102,
    /// #132): a turn that ended or was cut at the usage limit leaves its Worker `working` in the
    /// store, but no agent runs, so it takes no place. One read is not enough: an ended turn is
    /// resumed at the poll that reads it, and a session may still be booting.
    pub idle: &'a [ItemId],
}

/// A clone Jarvis made that failed, by repository and machine, with git's reason: it waits for
/// Try again (`repo.clone`), and the Items that wait for it say so (P5-R39).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FailedClone {
    /// The repository.
    pub repo: RepoName,
    /// The machine it failed on.
    pub host: HostName,
    /// Why, in words.
    pub reason: String,
}

impl Places<'_> {
    /// No machine known (the rules' own tests that predate the machines): no agents at once
    /// binds, and a start names no machine until it lands.
    pub(crate) const NONE: Places<'static> = Places {
        machines: &[],
        clones: &[],
        whole: None,
        failed: &[],
        idle: &[],
    };

    /// The machines that hold a clone of `repo`, in `tie`'s order (D10): every listed one in
    /// the user's order for `All`, the Tie's listed ones in its order for an `Order`.
    fn holding<'m>(&'m self, repo: &'m str, tie: &'m MachineTie) -> Vec<&'m Machine> {
        let holds = |machine: &&Machine| {
            self.clones
                .iter()
                .any(|clone| clone.host == machine.name && clone.repo.as_str() == repo)
        };
        match tie {
            MachineTie::All => self.machines.iter().filter(holds).collect(),
            MachineTie::Order(names) => names
                .iter()
                .filter_map(|name| self.machine(name))
                .filter(holds)
                .collect(),
        }
    }

    /// The machine named `name`, if known.
    fn machine(&self, name: &HostName) -> Option<&Machine> {
        self.machines.iter().find(|machine| machine.name == *name)
    }

    /// Whether the machine `name` is up; a machine not known counts as up (no machine facts).
    #[must_use]
    pub(crate) fn is_up(&self, name: &HostName) -> bool {
        self.machine(name).is_none_or(|machine| machine.up)
    }

    /// The first machine of `tie` that holds a clone of `repo` and is ticked and up: where a
    /// one-shot read of the clone runs (a review item's quick read). None while there is none.
    #[must_use]
    pub(crate) fn tied_clone(&self, repo: &str, tie: &MachineTie) -> Option<HostName> {
        self.holding(repo, tie)
            .into_iter()
            .find(|machine| machine.ticked && machine.up)
            .map(|machine| machine.name.clone())
    }

    /// The machine Item `item`'s work runs on: [`Item::machine`], else the first machine that
    /// holds its clone (where its start's fill would run). None with neither.
    #[must_use]
    pub(crate) fn machine_of(&self, item: &Item) -> Option<HostName> {
        item.machine().cloned().or_else(|| {
            self.holding(&item.repo, &MachineTie::All)
                .first()
                .map(|m| m.name.clone())
        })
    }

    /// Every Item of `view` and, from the whole state, every Item outside it, with its id.
    fn every_item<'s>(
        &'s self,
        view: &'s HudState,
    ) -> impl Iterator<Item = (&'s ItemId, &'s Item)> + 's {
        let outside = self.whole.into_iter().flat_map(move |whole| {
            whole
                .items
                .iter()
                .filter(move |(id, _)| !view.items.contains_key(*id))
        });
        view.items.iter().chain(outside)
    }

    /// The sessions that run on machine `name` now, counted on the whole workspace: each Item
    /// whose Worker or Agent is `working` there (a start in flight included) and whose session
    /// the engine did not read idle (issue #132: the HUD's "agents <running> of <limit>" counts
    /// the same way). A turn that ended or was cut at the usage limit leaves the session alive
    /// and the Worker `working` in the store, but no agent runs, so it keeps no place. One that
    /// is `blocked` waits on the user and frees its place; a machine that went down frees none
    /// until its agents are known gone. A one-shot call (a rating, a review) is no session.
    #[must_use]
    pub(crate) fn agents_on(&self, view: &HudState, name: &HostName) -> usize {
        self.every_item(view)
            .filter(|(id, item)| works(item) && !self.idle.contains(id))
            .filter(|(_, item)| self.machine_of(item).as_ref() == Some(name))
            .count()
    }
}

/// Whether `item`'s Worker or Agent is `working`: it holds an agent place.
fn works(item: &Item) -> bool {
    item.worker
        .as_ref()
        .is_some_and(|worker| worker.state == WorkerState::Working)
}

/// The starts a dispatch has made so far, by machine: they count under the agents at once as
/// the sessions that run do.
#[derive(Debug, Default)]
struct Taken {
    on: BTreeMap<HostName, usize>,
}

impl Taken {
    fn take(&mut self, machine: Option<&HostName>) {
        if let Some(machine) = machine {
            *self.on.entry(machine.clone()).or_default() += 1;
        }
    }
}

/// Where a start of `item` may go (user-flow P3 Task 7), with `taken` this dispatch's starts:
/// a machine that holds its clone, is up and has a free place (spec §5.3; issue #35: a batch has
/// no agents at once of its own). The machine its work already runs on
/// ([`Item::machine`]: its last Worker's, or its start card's choice) is the only one it may take
/// while the list has it; else the first that is up and free and whose room is above the floors
/// (bounded resources); an up and free one under a floor holds the start, [`Held::Room`]. With none, [`Held::Machine`] of the first: a start is never
/// sent to a machine that is down (the actor settles again when a machine comes back).
/// `Ok(None)` when no machine is known to hold the clone: the start's fill picks one.
fn place(
    view: &HudState,
    places: &Places<'_>,
    (item, tie): (&Item, &MachineTie),
    taken: &Taken,
) -> Result<Option<HostName>, Held> {
    // P5-C7: no start goes out on any machine while the ticked machines' accounts disagree.
    if let Some(line) = machines_disagree(places.machines) {
        return Err(Held::Accounts(line));
    }
    let free = |machine: &Machine| {
        places.agents_on(view, &machine.name)
            + taken.on.get(&machine.name).copied().unwrap_or_default()
            < usize::from(machine.agents_at_once)
    };
    // Its own machine while the list still has it; one removed from the list is no choice.
    let own = item.machine().and_then(|own| places.machine(own));
    let holding: Vec<&Machine> = match own {
        Some(own) => vec![own],
        None => places.holding(&item.repo, tie),
    };
    // D10, P5-R5, P5-R33: with no machine of its own yet, the Tie decides whether it waits for a
    // machine or for its clone ([`clone_hold`]).
    if own.is_none()
        && let Some(held) = clone_hold(places, &item.repo, tie)
    {
        return Err(held);
    }
    let Some(first) = holding.first() else {
        // No machine known (the rules' own tests): its own, if any; the fill picks one.
        return Ok(item
            .machine()
            .cloned()
            .filter(|_| places.machines.is_empty()));
    };
    // Only a ticked machine takes agents (D4).
    if let Some(open) = holding.iter().find(|machine| machine.ticked) {
        let ready: Vec<&&Machine> = holding
            .iter()
            .filter(|machine| machine.ticked && machine.up && free(machine))
            .collect();
        if let Some(machine) = ready.iter().find(|machine| machine.low.is_none()) {
            return Ok(Some(machine.name.clone()));
        }
        // Bounded resources: an up machine with a free place whose room is under a floor takes
        // no new start; the start waits for its room, never for a place.
        if let Some((machine, low)) = ready
            .iter()
            .find_map(|machine| Some((machine, machine.low.clone()?)))
        {
            return Err(Held::Room(machine.name.clone(), low));
        }
        return Err(Held::Machine(open.name.clone()));
    }
    Err(Held::Unticked(first.name.clone()))
}

/// What a start of `repo` waits for under its Tie `tie`, before any machine is free or not
/// (D10, P5-R5, P5-R33): an `Order` runs only on its machines (none listed, ticked and up:
/// [`Held::NoTiedMachine`], or [`Held::NoMachineToClone`] while none holds the clone; none of
/// them holds the clone: [`Held::Cloning`] on its first, never `All`); `All` runs where the
/// clones are, and with no machine holding one it clones on the first ticked machine that is up
/// ([`Held::Cloning`], or [`Held::CloneFailed`] while that clone failed) or, with none up,
/// waits ([`Held::NoMachineToClone`]). None when a machine of the Tie holds the clone, or no machine is
/// known (the rules' own tests).
#[must_use]
pub(crate) fn clone_hold(places: &Places<'_>, repo: &str, tie: &MachineTie) -> Option<Held> {
    if places.machines.is_empty() {
        return None;
    }
    let holding = places.holding(repo, tie);
    match tie {
        MachineTie::Order(_) => {
            let Some(first) = tied_machines(tie, places.machines).into_iter().next() else {
                // Only a repository no machine at all holds waits for its clone (M1).
                let cloned = places
                    .clones
                    .iter()
                    .any(|clone| clone.repo.as_str() == repo);
                return Some(if cloned {
                    Held::NoTiedMachine
                } else {
                    Held::NoMachineToClone
                });
            };
            holding.is_empty().then(|| cloning_on(places, repo, first))
        }
        MachineTie::All => {
            if !holding.is_empty() {
                return None;
            }
            let holds = |name: &HostName| {
                places
                    .clones
                    .iter()
                    .any(|clone| clone.host == *name && clone.repo.as_str() == repo)
            };
            Some(
                all_clones_on(places.machines, holds).map_or(Held::NoMachineToClone, |host| {
                    cloning_on(places, repo, host)
                }),
            )
        }
    }
}

/// [`Held::Cloning`] on `host`, or [`Held::CloneFailed`] with git's reason while the clone of
/// `repo` there failed and waits for Try again (P5-R39).
fn cloning_on(places: &Places<'_>, repo: &str, host: HostName) -> Held {
    match places
        .failed
        .iter()
        .find(|failed| failed.host == host && failed.repo.as_str() == repo)
    {
        Some(failed) => Held::CloneFailed(host, failed.reason.clone()),
        None => Held::Cloning(host),
    }
}

/// Whether `item` waits for its repository's clone (P5-R38): a `todo` Item with no live Worker
/// whose `next` is the board's [`WAITS_FOR_A_CLONE`] or the line [`clone_waits`] or the
/// dispatch wrote ("waits for its clone on <machine>", its own "no machine up" line, "clone
/// failed on <machine>: <reason>"); never the `Order`'s "no machine of this repository is up",
/// which a cloned repository's Item gets too (re-review 2 M1).
/// One with no Tier is not rated (a rating needs the clone); one rated in an earlier batch
/// (its rating kept) waits as well. A clone found reads it again.
#[must_use]
pub(crate) fn waits_for_a_clone(item: &Item) -> bool {
    item.class == Class::Todo
        && !has_live_worker(item)
        && item.next.as_deref().is_some_and(|line| {
            line.starts_with(WAITS_FOR_A_CLONE) || line.starts_with(CLONE_FAILED_ON)
        })
}

/// The Items of `next` that wait for their clone ([`waits_for_a_clone`]; a parked one too: an
/// open start card that lists it waits for nothing the clone changes), each
/// with the line of what it waits for under its Tie ([`clone_hold`]: "waits for its clone on
/// <machine>", "clone failed on <machine>: <reason>", "no machine of this repository is up"), and
/// one [`Work::CloneRepo`] per repository and machine (the actor starts a clone once; one that
/// failed waits for Try again). An Item whose clone a machine holds now keeps its line: the scan
/// that found the clone reads it again (`rules::clones_found`).
#[must_use]
pub(crate) fn clone_waits(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    parked: &BTreeSet<ItemId>,
    places: &Places<'_>,
) -> Vec<Work> {
    let waiting: Vec<(ItemId, String)> = next
        .items
        .iter()
        .filter(|(_, item)| {
            waits_for_a_clone(item) && super::review_connect::connects_by_itself(item)
        })
        .map(|(id, item)| (id.clone(), item.repo.clone()))
        .collect();
    let mut work: Vec<Work> = Vec::new();
    for (id, repo) in waiting {
        let tie = setup_of(next, inbox, &repo).machines.value;
        let Some(held) = clone_hold(places, &repo, &tie) else {
            // A machine holds the clone now. A request's Item has no probe to read it again
            // (`rules::clones_found`): it is released here, and rated.
            let released = next
                .items
                .get_mut(&id)
                .filter(|item| item.source == super::carry::FROM_THE_HUD)
                .map(|item| item.next = None)
                .is_some();
            if released {
                work.extend(
                    super::carry::to_rate(next, parked)
                        .into_iter()
                        .filter(|rate| rate.item() == Some(&id)),
                );
            }
            continue;
        };
        if let (Held::Cloning(host), Ok(repo)) = (&held, RepoName::new(&repo)) {
            let clone = Work::CloneRepo {
                repo,
                host: host.clone(),
            };
            if !work.contains(&clone) {
                work.push(clone);
            }
        }
        if let Some(item) = next.items.get_mut(&id) {
            item.next = Some(held.next());
        }
    }
    work
}

/// Whether a start of `item` outside the dispatch (a restart, an escalation, a branch start) has
/// room (user-flow P3 Task 7): none when its Worker is `working` (it holds its place); else
/// [`place`]'s hold, on the machine its work runs on.
#[must_use]
pub(crate) fn restart_place(
    view: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    places: &Places<'_>,
    item: &Item,
) -> Option<Held> {
    if works(item) {
        return None;
    }
    let tie = setup_of(view, inbox, &item.repo).machines.value;
    place(view, places, (item, &tie), &Taken::default()).err()
}
/// The first of the Setup's Worker ports (`ResolvedSetup::worker_ports`: the whole
/// repository's server's 16, then each Part's, issue #7) that no live Worker holds (`held`)
/// and nothing listens on; `None` when none is free, and when the Setup has no dev server.
#[must_use]
pub(crate) fn free_port(
    setup: &ResolvedSetup,
    held: &[u16],
    listening: &BTreeSet<u16>,
) -> Option<u16> {
    setup
        .worker_ports()
        .into_iter()
        .find(|port| !held.contains(port) && !listening.contains(port))
}

/// Which `todo` Items start now and why the others wait (spec §3, "Dispatch"; D23). In
/// dispatch order, a rated `todo` Item with no live Worker that is not parked:
///
/// - what starts is its Worker ([`StartKind::First`]), or first an Agent: the Research session
///   for a Research Item (a request's too: it needs no issue; one that reported is neither
///   started nor held, `research::has_report`: its card or its write holds it; while its `next`
///   says its issue's comments are read, or did not read, [`Held::ReportRead`], 2C-U14), the
///   design Agent for a `design: needed` Item
///   whose Setup has the design check (Ruling 2C-P4: without it the design reads `none`),
///   whose route answer is Generate and that has no pick `choice` yet;
/// - a rating `choice` of it with no answer taken (a clarify aside) is [`Held::Answer`] (an
///   open route or pick among them), and so is an open On Hold proposal (2C-U2); an Item at
///   an On Hold step (`hold::holds_the_item`: its `dependsOn` read, its writes in flight or
///   failed) is [`Held::OnHoldStep`];
/// - a plan that runs after another Item whose PR has not merged is [`Held::After`] (issue
///   #94, `plan_files::waits_for`), before any place is counted;
/// - its repository's Setup not confirmed is [`Held::Setup`] (user-flow spec §10 rule 2);
/// - an open trust `confirm` or reviewer `choice` of its repository this Run is
///   [`Held::Untrusted`] (a No'd one made the Item `blocked`: it is no `todo`);
/// - with no machine that holds its clone free, [`Held::Machine`] ([`place`], counted on the
///   whole workspace, P3 Task 7; issue #35: a batch has no agents at once of its own);
/// - with its repository's dev server down ([`PortFacts::down`]), [`Held::DevServer`];
/// - with a dev server and no [`free_port`], [`Held::Port`];
/// - else it starts, with its port.
///
/// An Agent counts under the agents at once as a Worker does, but takes no port and
/// waits on no dev server (2C-U8): the last two holds are a Worker's only.
///
/// An unrated Item, a parked one and one with a live Worker are neither started nor held:
/// their `next` says why already. Before the first gate's Yes ([`start_card::passed`]) nothing
/// starts and nothing is held: the gate's plan says what waits. Past it, an Item a gate still
/// decides, or left out, is [`Held::Gate`] (Plan 3B, [`start_card::held_by_the_gate`]), after a
/// read in flight, whose line its result looks for.
///
/// `assumed` (a start card's rows, [`starts_now`]) are dispatched as if a Start admitted them:
/// no card holds them, and the batch need not be past its first Start.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "one chain of holds in their order; each is one branch"
)]
fn to_dispatch(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    facts: &DispatchFacts<'_>,
    assumed: Option<&[ItemId]>,
) -> Dispatching {
    if state.workspace.live().is_none() || (assumed.is_none() && !start_card::passed(state, inbox))
    {
        return Dispatching::default();
    }
    let gate_hold = |id: &ItemId| match assumed {
        Some(rows) if rows.contains(id) => None,
        Some(_) if !start_card::passed(state, inbox) => Some(start_card::WAITS_FOR_A_GATE),
        _ => start_card::held_by_the_gate(state, inbox, id),
    };
    let run = &state.workspace;
    let waits_on = waits_on_repo(state, inbox);
    let mut taken = Taken::default();
    let mut ports = held_ports(state);
    let mut setups: BTreeMap<&str, ResolvedSetup> = BTreeMap::new();
    let mut dispatching = Dispatching::default();
    let candidates = state.items.iter().filter(|(id, item)| {
        item.class == Class::Todo
            && item.tier.is_some()
            && !has_live_worker(item)
            && !facts.parked.contains(*id)
            // Jarvis never pushes to a teammate's PR: a review item that is not taken over.
            && super::review_start::may_start_a_worker(item)
            // A Research Item that reported waits on its REPORT card or its write; its `next`
            // says which (`domain::research`).
            && !(is_research(state, inbox, item) && has_report(item))
            // A Brainstorm Item whose session started waits on its cards, its write or the
            // session's resume (`domain::brainstorm`): never a second session.
            && !(brainstorm::is_brainstorm(state, inbox, item) && brainstorm::started(item))
    });
    for (id, item) in candidates {
        let mut host = None;
        let setup = setups
            .entry(item.repo.as_str())
            .or_insert_with(|| setup_of(state, inbox, &item.repo));
        let research = is_research(state, inbox, item);
        // A plan written and not approved yet waits (its review, the user's answer): nothing
        // starts, no second planner and no Worker on an unchecked plan (spec §4); its history
        // says where it is ("plan written (<k> KiB)"), no held line. With no plan, `kind_of`
        // starts the planner: so the dispatch never starts what `planner::start_plan` holds.
        let plan_rule = flow::plan_rule_for(state, inbox, id);
        if planner::step(plan_rule, inbox, id, item) == PlanStep::Waits {
            continue;
        }
        let kind = kind_of(state, inbox, id, item);
        let agent = kind.role().is_some();
        let reading = item
            .next
            .as_deref()
            .filter(|line| research && waits_on_read(line));
        let on_hold_step = item
            .next
            .as_deref()
            .filter(|line| hold::holds_the_item(line));
        // A read in flight keeps its line first: its result looks for it (the Research
        // read, the `dependsOn` read, the On Hold check); then the gate's hold.
        let held = if let Some(line) = reading {
            Some(Held::ReportRead(line.to_owned()))
        } else if let Some(line) = on_hold_step {
            Some(Held::OnHoldStep(line.to_owned()))
        } else if let Some(line) = gate_hold(id) {
            Some(Held::Gate(line))
        } else if let Some(line) = plan_files::waits_for(state, item) {
            Some(Held::After(line))
        } else if waits_on_rating(state, inbox, id)
            || !hold::open_proposals(state, inbox, id).is_empty()
        {
            Some(Held::Answer)
        } else if !is_confirmed(state, &item.repo) {
            Some(Held::Setup)
        } else if let Some(held) = repo_hold(run, &waits_on, &item.repo) {
            Some(held)
        } else if let Err(held) =
            place(state, &facts.places, (item, &setup.machines.value), &taken).map(|at| host = at)
        {
            Some(held)
        } else if agent {
            None
        } else {
            item.repo_name()
                .and_then(|repo| facts.ports.down.get(&repo))
                .map(|reason| Held::DevServer(reason.clone()))
        };
        // The usage window last (spec §8.7): a start held for room asks no probe nor card.
        let held = held.or_else(|| {
            let check = facts.window.filter(|_| facts.guarded.is_none())?;
            let cell = start_cell(item, &kind, &bounds_of(inbox, &item.repo))?;
            window_room(state, (item, &kind), cell, check).err()
        });
        // The trust write last (final review 1): only a start that nothing else holds sends it.
        if let Some(held) = held.or_else(|| trust_hold(run, &item.repo)) {
            // A start held for its trust write counts under the agents at once (final review 1).
            if held == Held::Trusting {
                taken.take(host.as_ref());
            }
            dispatching.held.push((id.clone(), held));
            continue;
        }
        let port = if !agent && setup.runs_a_dev_server() {
            let Some(port) = free_port(setup, &ports, &facts.ports.listening) else {
                dispatching.held.push((id.clone(), Held::Port));
                continue;
            };
            ports.push(port);
            Some(port)
        } else {
            None
        };
        taken.take(host.as_ref());
        dispatching.start.push(Start {
            item: id.clone(),
            port,
            kind,
            host,
        });
    }
    dispatching
}

/// The rows of a start card (`rows`) the dispatch would start now if the user pressed Start
/// (Ruling R22), each with the machine it would start on: [`to_dispatch`] with them admitted, so
/// a row starts now only with a free place in its batch and on a machine (P3 Task 7); and only
/// on a machine that is up, and while the workspace is not paused. Under the write guard a
/// start it would make counts (its "would start" line is what Start does then). A row that
/// waits names why when the HUD has a word for it (Ruling R34, [`Held::wait`], with the usage
/// rule's threshold, [`Held::usage_above`]): every row `paused` while the workspace is; a row
/// held for something else is not in the map.
#[must_use]
pub(crate) fn starts_now(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    rows: &[ItemId],
    facts: &DispatchFacts<'_>,
) -> BTreeMap<ItemId, Result<Option<HostName>, RowWait>> {
    if state.workspace.paused.is_some() {
        return rows
            .iter()
            .map(|id| (id.clone(), Err(StartWait::Paused.into())))
            .collect();
    }
    let dispatching = to_dispatch(state, inbox, facts, Some(rows));
    let rules = facts.window.map(|check| check.rules);
    let held = dispatching
        .held
        .into_iter()
        .filter(|(id, _)| rows.contains(id))
        .filter_map(|(id, held)| {
            let wait = RowWait {
                wait: held.wait(&facts.places)?,
                usage_above: held.usage_above(rules),
            };
            Some((id, Err(wait)))
        });
    dispatching
        .start
        .into_iter()
        .filter(|start| rows.contains(&start.item))
        .map(|start| match start.host {
            Some(host) if !facts.places.is_up(&host) => {
                (start.item, Err(StartWait::MachineDown.into()))
            }
            host => (start.item, Ok(host)),
        })
        .chain(held)
        .collect()
}

/// "What holds work now" (board 5.16, the snapshot's `holds`, Ruling R43): each Item of `state`
/// whose work waits, in id order, with the engine's line for why and its [`StartWait`]: a step
/// the pause holds (`paused: <step>`), and a start with no live Worker that waits for a free
/// agent place (on a machine of `machines` that is down: `machineDown`, "<machine> is down"),
/// for the usage rules (the probe, the Usage card, its No, the
/// hold rule), for its repository's Setup, its machine's tick, the accounts, or its Tie (no
/// tied machine up: `machineDown`; its clone being made: `cloning`). A parked Item (`parked`) is neither started nor
/// held: its line is an old one.
#[must_use]
pub(crate) fn holds_now(
    state: &HudState,
    parked: &BTreeSet<ItemId>,
    machines: &[Machine],
) -> Vec<HoldLine> {
    state
        .items
        .iter()
        .filter(|(id, _)| !parked.contains(*id))
        .filter_map(|(id, item)| {
            let line = item.next.as_deref()?;
            let (wait, reason) = hold_of(item, line, machines)?;
            Some(HoldLine {
                item: id.clone(),
                reason,
                wait,
            })
        })
        .collect()
}

/// Whether `item` is held now (issue #30): its `next` is a line [`holds_now`] lists (a free
/// place, the usage window, a machine, the Setup, the pause, another person's work), so it
/// waits and goes on by itself or by that person, and is no block.
#[must_use]
pub(crate) fn held_now(item: &Item) -> bool {
    item.next
        .as_deref()
        .is_some_and(|line| hold_of(item, line, &[]).is_some())
}

/// What Item `item`'s `next` line `line` says holds it ([`holds_now`]); none for any other line.
fn hold_of(item: &Item, line: &str, machines: &[Machine]) -> Option<(StartWait, String)> {
    if line.starts_with(PAUSED_LEAD) {
        return Some((StartWait::Paused, line.to_owned()));
    }
    if has_live_worker(item) {
        return None;
    }
    if board::waits_on_a_person(line) {
        // Issue #30: its why and what ends it; who has it and since when stay on the Item.
        let reason: Vec<&str> = line.split(" · ").take(2).collect();
        return Some((StartWait::Person, reason.join(" · ")));
    }
    if is_unticked_line(line) {
        return Some((StartWait::Unticked, line.to_owned()));
    }
    if is_accounts_line(line) {
        return Some((StartWait::OtherAccount, line.to_owned()));
    }
    if line == NO_TIED_MACHINE_UP {
        return Some((StartWait::MachineDown, line.to_owned()));
    }
    if line == CLONE_WAITS_FOR_A_MACHINE {
        return Some((StartWait::MachineDown, line.to_owned()));
    }
    if line.starts_with(WAITS_FOR_A_CLONE) {
        return Some((StartWait::Cloning, line.to_owned()));
    }
    if line.starts_with(CLONE_FAILED_ON) {
        return Some((StartWait::CloneFailed, line.to_owned()));
    }
    if let Some((wait, _)) = room_line(line) {
        return Some((wait, line.to_owned()));
    }
    if let Some(name) = line.strip_prefix(WAITS_FOR_A_PLACE_ON) {
        let down = machines
            .iter()
            .any(|machine| machine.name.as_str() == name && !machine.up);
        return Some(if down {
            (StartWait::MachineDown, format!("{name} is down"))
        } else {
            (StartWait::Agent, line.to_owned())
        });
    }
    let wait = if is_place_line(line) {
        StartWait::Agent
    } else if is_window_line(line) {
        StartWait::Usage
    } else if line == WAITS_FOR_THE_SETUP {
        StartWait::Setup
    } else {
        return None;
    };
    Some((wait, line.to_owned()))
}

/// The Worker ports `state` holds: a Worker's port is held while it lives and while its PR is
/// open (`in-review`), until a read reports the merge; a `blocked` Item lets it go. A deep
/// review's QA that serves on a Worker port holds it while it is in flight (Task 17e).
pub(super) fn held_ports(state: &HudState) -> Vec<u16> {
    held_ports_among(state.items.values())
}

/// The Worker ports `items` hold, as [`held_ports`] reads them: each live Worker's, and each
/// deep review's QA in flight that took one (Task 17e), which serves there in place of a Worker.
pub(crate) fn held_ports_among<'a>(items: impl IntoIterator<Item = &'a Item>) -> Vec<u16> {
    items
        .into_iter()
        .flat_map(|item| {
            let worker = (has_live_worker(item) || item.class.follows_a_pr())
                .then(|| item.worker.as_ref()?.port)
                .flatten();
            worker
                .into_iter()
                .chain(super::deep_review::qa::held_port(item))
        })
        .collect()
}

/// The port a start of `item` outside the dispatch takes (a message's Worker on its branch,
/// Plan 2B Task 6), as [`to_dispatch`] gives one: [`free_port`] of its repository's Setup
/// past the ports `state` holds and those `ports` found listening; `Ok(None)` without a dev
/// server.
///
/// # Errors
///
/// [`Held::DevServer`]: its repository's dev server did not start ([`PortFacts::down`]);
/// [`Held::Port`]: its Setup runs a dev server and no Worker port is free.
pub(crate) fn start_port(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &Item,
    ports: &PortFacts,
) -> Result<Option<u16>, Held> {
    if let Some(reason) = item.repo_name().and_then(|repo| ports.down.get(&repo)) {
        return Err(Held::DevServer(reason.clone()));
    }
    let setup = setup_of(state, inbox, &item.repo);
    if !setup.runs_a_dev_server() {
        return Ok(None);
    }
    free_port(&setup, &held_ports(state), &ports.listening)
        .map(Some)
        .ok_or(Held::Port)
}

/// Whether the QA of `item`'s change at the commit `sha` uses a dev server: its repository's
/// whole one, or a server of a Part the change touches ([`qa_parts`], issue #7). A Worker's
/// `QA:` line then waits for the servers' `Ok` before the QA author runs (spec §2).
#[must_use]
pub(crate) fn runs_a_dev_server(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &Item,
    sha: &str,
) -> bool {
    let setup = setup_of(state, inbox, &item.repo);
    setup.dev_server.value.is_some() || !setup.qa_parts(item.changed_paths_at(Some(sha))).is_empty()
}

/// The folders of the Parts whose dev servers the QA of `item`'s change at the commit `sha`
/// uses (`ResolvedSetup::qa_parts`, issue #7): those its change touches, as the Checks' diff
/// read it at that commit; every Part with a server when that change was not read.
#[must_use]
pub(crate) fn qa_parts(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &Item,
    sha: &str,
) -> Vec<String> {
    setup_of(state, inbox, &item.repo).qa_parts(item.changed_paths_at(Some(sha)))
}

/// Whether step 4 claims Item `id` (`starting`, in the commit's state) at its first start:
/// its verdict (`flow::verdicts`, P4 Task 3). A claim switched off, or one whose Run when does
/// not hold, assigns nobody, and the history says why, once per batch (`began_at`).
fn claim_runs(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    starting: &mut Item,
    (now, began_at): (&Timestamp, Option<u64>),
) -> bool {
    match flow::step_verdict(state, inbox, (Some(id), starting), BuiltInStep::Claim, None) {
        flow::Judged::Skipped(why) => {
            if why.is_a_choice() {
                let line = flow::skipped_line(BuiltInStep::Claim, &why);
                starting.add_once(now, line, began_at);
            }
            false
        }
        _ => true,
    }
}

/// Whether `line` is a `next` the dispatch writes on a held Item ([`Held::next`]).
fn is_held_line(line: &str) -> bool {
    [
        WAITS_FOR_ANSWER,
        WRITES_THE_TRUST,
        WAITS_FOR_THE_SETUP,
        RESEARCH_WAITS_FOR_GATE,
        DESIGN_WAITS_FOR_GATE,
        WAITS_FOR_PORT,
        WAITS_FOR_THE_BOARD,
    ]
    .contains(&line)
        || is_place_line(line)
        || is_machine_line(line)
        || room_line(line).is_some()
        || line.starts_with(DEV_SERVER_DOWN)
        || line.starts_with(guard::WOULD_START)
        || is_window_line(line)
}

/// Whether the Item's rating says a design is needed.
pub(crate) fn needs_design(item: &Item) -> bool {
    item.rating
        .as_ref()
        .is_some_and(|rating| rating.design == Design::Needed)
}

/// Whether step 4b runs for `item` (`id` when the caller has it): its verdict
/// (`flow::verdicts`, P4 Task 3) runs or asks: the step on, its Run when holding, and the
/// rating saying `design: needed`.
pub(crate) fn design_runs(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: Option<&ItemId>,
    item: &Item,
) -> bool {
    matches!(
        flow::step_verdict(state, inbox, (id, item), BuiltInStep::Design, None),
        flow::Judged::Runs | flow::Judged::AsksFirst | flow::Judged::AsksYou(_)
    )
}

/// Whether `item` takes the design route (spec §7): its rating says `design: needed` and its
/// repository's Setup has the design check on. Without it the design reads `none` (Ruling
/// 2C-P4).
#[must_use]
pub(crate) fn takes_the_design_route(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &Item,
) -> bool {
    needs_design(item) && design_runs(state, inbox, None, item)
}

/// What starts first on Item `id` (`item`, its repository's Setup `setup`): the Research
/// session for a Research Item, the Brainstorm session for a Brainstorm Item (its only start),
/// the design Agent for a `design: needed` Item under the design check whose
/// route answer is Generate and that wants proposals (no pick yet, or a pick answered `Revise:`,
/// `design::wants_proposals`, issue #3), the planner Agent for an Item planned
/// first with no plan yet (`planner::step`), else the Item's Worker.
fn kind_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
) -> StartKind {
    if is_research(state, inbox, item) {
        StartKind::Agent { role: Role::Cause }
    } else if brainstorm::is_brainstorm(state, inbox, item) {
        // Its only start is its session (D7): never a design Agent, a planner or a Worker.
        StartKind::Agent {
            role: Role::Brainstorm,
        }
    } else if needs_design(item)
        && design_runs(state, inbox, Some(id), item)
        && design::route(state, inbox, id) == Some(Route::Generate)
        && design::wants_proposals(state, inbox, id)
    {
        StartKind::Agent { role: Role::Design }
    } else if planner::step(flow::plan_rule_for(state, inbox, id), inbox, id, item)
        == PlanStep::Plan
    {
        // After the design pick (spec §2): the planner gets it.
        StartKind::Agent { role: Role::Plan }
    } else {
        StartKind::First
    }
}

/// What a start of Item `id` outside the dispatch starts first (a `retry` of an Item with no
/// Worker: an Agent's start that failed left none, so no role to read), by the rule
/// [`to_dispatch`] starts it by.
#[must_use]
pub(crate) fn start_kind(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
) -> StartKind {
    kind_of(state, inbox, id, item)
}

/// The Items' `next` before the gate's Yes (D23): a rated `todo` Research Item says
/// [`RESEARCH_WAITS_FOR_GATE`]; a `design: needed` one whose route answer is Generate
/// [`DESIGN_WAITS_FOR_GATE`] (only under a Setup with the design check, Ruling 2C-P4). It
/// never hides another `next`: it writes only where `next` is empty or one of these two
/// lines, so "waits for your answer", or a later step's line, stays. A parked Item loses
/// these two lines (the plan marks it parked, as [`dispatch_again`] drops a parked Item's held
/// line); one with a live Worker keeps its `next`. The rules run it on each commit of a live
/// Run before the Yes (the gate's Settled, a route's answer); past the Yes [`dispatch_again`]
/// writes every `next` instead.
#[must_use]
pub(crate) fn before_the_gate(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> HudState {
    let parked = parked(state, inbox);
    let mut next = state.clone();
    for (id, item) in &mut next.items {
        let gate_line = item
            .next
            .as_deref()
            .is_some_and(|line| line == RESEARCH_WAITS_FOR_GATE || line == DESIGN_WAITS_FOR_GATE);
        let free = gate_line || item.next.as_deref().is_none_or(str::is_empty);
        if parked.contains(id) && gate_line && !has_live_worker(item) {
            item.next = None;
            continue;
        }
        if !free
            || item.class != Class::Todo
            || item.tier.is_none()
            || has_live_worker(item)
            || parked.contains(id)
        {
            continue;
        }
        if is_research(state, inbox, item) {
            item.next = Some(RESEARCH_WAITS_FOR_GATE.to_owned());
        } else if takes_the_design_route(state, inbox, item)
            && design::route(state, inbox, id) == Some(Route::Generate)
        {
            item.next = Some(DESIGN_WAITS_FOR_GATE.to_owned());
        }
    }
    next
}

/// Whether a rating `choice` of Item `id` has no answer taken (a clarify aside).
pub(crate) fn waits_on_rating(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> bool {
    state.questions.iter().any(|(question_id, question)| {
        matches!(question, Question::Choice { .. })
            && question.item() == Some(id)
            && !answered(question_id, question, inbox)
    })
}

/// The bound of Item `item`'s start's one rule (`agents::started_since`, less
/// `agents::CLOCK_SKEW`): the rows that started at or after it are candidates. The time a
/// Stop took back the Item's start (`item.startTakenBackAt`, Ruling I-8), so the row that
/// start's `--bg` made is the orphan start's own; else the live Run's `beganAt`, so an earlier
/// Run's row of the name is never adopted. None without either: no bound.
#[must_use]
pub(crate) fn start_bound(state: &HudState, item: &ItemId) -> Option<u64> {
    state
        .items
        .get(item)
        .and_then(|item| item.start_taken_back_at)
        .or_else(|| state.workspace.began_at())
}

/// What dispatching again commits, past the gate's Yes ([`start_card::passed`]) on a live Run that
/// is not booting: each Item [`to_dispatch`] starts gets its Worker, `working` with its port
/// and no id (the start's result writes the id, D24's count and the in-flight start cap read
/// it), its `next` cleared, and a [`Work::Dispatch`]; each held Item's `next` says why it
/// waits. `None` before the
/// gate's Yes, and when nothing changes. The rules run it after each commit that can free a
/// slot or a condition (an answer, a `settings` doc, a rating landed, a Worker that ended).
///
/// Under the write guard (`facts.guarded`, U18) each start is held instead: the Item keeps
/// no Worker and gets no work, its `next` is [`Held::Guarded`]'s "would start <name>" line,
/// written once in its history since `batch.beganAt`. The starts still count against the
/// agents at once within this dispatch, so the lines name what a Run without the
/// guard would start now (the other Items wait for a slot as they would), but no slot is
/// held: the next dispatch holds the same Items again.
///
/// A followed PR's Item says what a gate decided too ([`gate_lines`]).
#[must_use]
pub(crate) fn dispatch_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    facts: &DispatchFacts<'_>,
) -> Option<(HudState, Vec<Work>)> {
    let run = state.workspace.live()?;
    if run.state == BatchState::Booting || !start_card::passed(state, inbox) {
        return None;
    }
    let Dispatching { start, held } = to_dispatch(state, inbox, facts, None);
    let mut next = state.clone();
    let mut work = Vec::new();
    let began_at = Some(run.began_at);
    for Start {
        item,
        port,
        kind,
        host,
    } in start
    {
        if let Some(now) = facts.guarded {
            if let Some(held) = next.items.get_mut(&item) {
                let line = Held::Guarded {
                    name: WorkerName::of_item_as(held, kind.role()),
                    since: began_at,
                }
                .next();
                guard::hold(held, line, began_at, now);
            }
            continue;
        }
        let mut stored = None;
        let mut orphan = false;
        let mut claim = None;
        if let Some(starting) = next.items.get_mut(&item) {
            stored = starting
                .worker
                .as_ref()
                .and_then(|worker| worker.id.clone());
            // A start a Stop took back may have run its `--bg` (Ruling I-8): its row, whatever
            // its turn, is this start's own ([`start_bound`] bounds the one rule).
            orphan = starting.start_taken_back_at.is_some();
            // An Agent's role is written before any fill (Ruling 2C-P7): its name follows it.
            // The machine is named when the start is sent (P3 Task 7, D7): every later step of
            // the Item runs there, and the HUD reads MACHINE DOWN · STARTING from it.
            let mut worker = match kind.role() {
                Some(role) => Worker::agent(role),
                None => Worker::new(WorkerState::Working, port),
            };
            worker.host = host;
            starting.worker = Some(worker);
            starting.next = None;
            // The claim goes with the Item's first start (spec §9.1), once per Run: the
            // Worker's prompt says the issue is assigned and its card moved. The step is
            // `Claim` while that claim is in flight (its outcome makes it `Implement`), which
            // is what a resumed Run reads to send it again. The planner's start enters the
            // plan (spec §6.2 step 5).
            if kind == StartKind::First {
                let claims = claim_runs(state, inbox, &item, starting, (facts.now, began_at));
                claim = (claims && claim::due(starting, began_at))
                    .then(|| starting.issue_key())
                    .flatten();
                let step = if claim.is_some() {
                    FlowStep::Claim
                } else {
                    FlowStep::Implement
                };
                enter_step(starting, Some(step), facts.now);
            } else if kind.role() == Some(Role::Plan) {
                enter_step(starting, Some(FlowStep::Plan), facts.now);
            }
        }
        work.push(Work::Dispatch {
            item: item.clone(),
            port,
            stored,
            orphan,
            kind,
        });
        if let Some(key) = claim {
            work.push(Work::Claim {
                item,
                key,
                beside: BesideOthers::Ask,
            });
        }
    }
    for (item, why) in held {
        if let Some(waiting) = next.items.get_mut(&item) {
            waiting.next = Some(why.next());
        }
    }
    gate_lines(state, inbox, &mut next);
    // A parked Item is neither started nor held: a line the dispatch wrote before it was
    // parked no longer says why it waits (the plan marks it parked).
    for (id, item) in &mut next.items {
        if facts.parked.contains(id)
            && !has_live_worker(item)
            && item.next.as_deref().is_some_and(is_held_line)
        {
            item.next = None;
        }
    }
    (next != *state || !work.is_empty()).then_some((next, work))
}

/// A gate's answer on each followed PR's Item with no live Worker (final review I4), past the
/// first Yes: [`start_card::held_by_the_gate`]'s line, or its ours line gone once the Item is admitted.
/// Derived on every commit, so a board change that wipes `next` undoes nothing and a PR that does
/// not change says what the gate decided with no read. A line that says more (a draft, a held fix,
/// a follow-up that waits) stays: its own step clears it.
fn gate_lines(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, next: &mut HudState) {
    for (id, item) in &mut next.items {
        if !item.class.follows_a_pr() || item.pr.is_none() || has_live_worker(item) {
            continue;
        }
        let written = item.next.as_deref().unwrap_or_default();
        let ours = written == start_card::WAITS_FOR_A_GATE || written == start_card::LEFT_OUT;
        if !ours && !written.is_empty() {
            continue;
        }
        match start_card::held_by_the_gate(state, inbox, id) {
            Some(line) if written != line => item.next = Some(line.to_owned()),
            None if ours => item.next = Some(String::new()),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use serde_json::{Value, json};

    use super::{
        DispatchFacts, Dispatching, Held, Low, Places, PortFacts, Start,
        WAITS_FOR_A_BUILD_PLACE_ON, WAITS_FOR_A_MODEL_PLACE_ON, WAITS_FOR_A_PLACE_ON,
        WAITS_FOR_ANSWER, WAITS_FOR_DISK_ON, WAITS_FOR_MEMORY_ON, WAITS_FOR_THE_SETUP,
        WAITS_FOR_THE_WINDOW, WAITS_FOR_THE_WINDOW_CARD, free_port, holds_now, is_held_line,
        is_place_line, is_window_line,
    };

    fn to_dispatch(
        state: &HudState,
        inbox: &BTreeMap<InboxId, InboxDoc>,
        facts: &DispatchFacts<'_>,
    ) -> Dispatching {
        super::to_dispatch(state, inbox, facts, None)
    }

    fn dispatch_again(
        state: &HudState,
        inbox: &BTreeMap<InboxId, InboxDoc>,
        facts: &DispatchFacts<'_>,
    ) -> Option<(HudState, Vec<Work>)> {
        let (mut next, work) = super::dispatch_again(state, inbox, facts)?;
        next.workspace.clone_from(&state.workspace);
        (next != *state || !work.is_empty()).then_some((next, work))
    }
    use crate::domain::board::CloneCandidate;
    use crate::domain::carry::examples::{item, question, rated, request, state};
    use crate::domain::design::GENERATE;
    use crate::domain::examples::item_id;
    use crate::domain::examples::{agents_rows, at, dev_rows, merged, with_rows};
    use crate::domain::host::{AccountFit, HostName, Machine};
    use crate::domain::ids::{BatchId, RepoName};
    use crate::domain::question::StartWait;
    use crate::domain::rating::Design;
    use crate::domain::repo_setup::ResolvedSetup;
    use crate::domain::routing;
    use crate::domain::rules::Work;
    use crate::domain::worker::Role;
    use crate::domain::worker::StartKind;
    use crate::domain::workspace::BatchState;
    use crate::domain::{
        Class, HudState, InboxDoc, InboxId, Item, ItemId, Question, QuestionId, Timestamp, Worker,
        WorkerState,
    };

    const START: &str = "1793530000000-start-a1";
    const STARTED: &str = "2026-11-01T10:30:00.000Z";
    const ASKED: &str = "2026-11-01T11:00:00.000Z";
    const NOW: &str = "2026-11-01T12:00:00.000Z";

    fn id(text: &str) -> InboxId {
        InboxId::new(text).unwrap()
    }

    fn ids(items: &[&str]) -> Vec<Start> {
        items
            .iter()
            .map(|item| Start {
                item: item_id(item),
                host: None,
                port: None,
                kind: StartKind::First,
            })
            .collect()
    }

    fn todo(n: u32) -> Item {
        rated(
            item("acme/demo", n, "todo"),
            "sonnet/high",
            "standard",
            None,
        )
    }

    fn with_worker(mut item: Item, state: WorkerState, port: Option<u16>) -> Item {
        item.worker = Some(Worker {
            state,
            port,
            id: Some("w1".to_owned()),
            session_id: None,
            host: None,
            last_result: None,
            resumed: false,
            delivered: false,
            role: None,
            pending: None,
            held: false,
            blocked_after_deny: false,
            conflict: None,
            last_message: None,
            escalated: false,
            granted: false,
            window_held: false,
            try_began: None,
            pr_text: None,
            fix_turn: None,
            resume_turn: None,
            answers_at_qa: false,
            start_unconfirmed: false,
        });
        item
    }

    fn doc(value: &Value) -> InboxDoc {
        serde_json::from_value(value.clone()).unwrap()
    }

    fn start_doc() -> InboxDoc {
        doc(&json!({
            "kind": "newBatch", "source": {"type": "iteration", "project": "acme/6"},
            "name": null, "newItems": "ask",
            "batch": "run",
            "at": STARTED, "doneAt": STARTED, "note": null
        }))
    }

    fn gate() -> Question {
        doc_question(&json!({
            "kind": "confirm", "item": null, "repo": "", "question": "Start the Workers for this plan?",
            "recommended": null, "evidence": crate::domain::start_card::GATE_EVIDENCE,
            "options": ["Yes", "No"], "draft": "plan", "askedAt": ASKED
        }))
    }

    fn doc_question(value: &Value) -> Question {
        serde_json::from_value(value.clone()).unwrap()
    }

    fn answer(question: &str, asked_at: &str, text: &str, at: &str) -> InboxDoc {
        doc(&json!({
            "kind": "answer", "question": question, "questionAskedAt": asked_at,
            "answer": text, "attachments": [], "at": at, "doneAt": at, "note": null
        }))
    }

    /// The inbox of a Run, its gate answered Yes.
    fn inbox() -> BTreeMap<InboxId, InboxDoc> {
        BTreeMap::from([
            (id(START), start_doc()),
            (
                id("1793534400000-answer-g"),
                answer("run-1", ASKED, "Yes", "2026-11-01T11:30:00.000Z"),
            ),
        ])
    }

    /// A waiting batch of `items`, its gate `run-1` asked.
    fn batch_of(items: Vec<(&str, Item)>) -> HudState {
        let mut state = state(items, vec![("run-1", gate())]);
        crate::domain::examples::put_batch(&mut state);
        state
    }

    fn dispatch(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Dispatching {
        dispatch_with(state, inbox, &BTreeSet::new())
    }

    fn dispatch_with(
        state: &HudState,
        inbox: &BTreeMap<InboxId, InboxDoc>,
        parked: &BTreeSet<ItemId>,
    ) -> Dispatching {
        to_dispatch(
            state,
            inbox,
            &DispatchFacts {
                parked,
                ports: &PortFacts::default(),
                guarded: None,
                window: None,
                now: &at(NOW),
                places: crate::domain::dispatch::Places::NONE,
            },
        )
    }

    /// A read says which ports listen and clears the repositories it found up; a check sets or
    /// clears its own repository's reason.
    #[test]
    fn port_facts_learn_from_a_read_and_a_check() {
        let demo = crate::domain::RepoName::new("acme/demo").unwrap();
        let api = crate::domain::RepoName::new("acme/api").unwrap();
        let mut facts = PortFacts::default();

        facts.learn_check(&demo, &Err("no script".to_owned()));
        facts.learn_check(&api, &Err("port taken".to_owned()));
        assert_eq!(
            facts.down,
            BTreeMap::from([
                (api.clone(), "port taken".to_owned()),
                (demo.clone(), "no script".to_owned())
            ])
        );

        facts.learn_read(BTreeSet::from([3101]), std::slice::from_ref(&demo));
        assert_eq!(facts.listening, BTreeSet::from([3101]));
        assert_eq!(
            facts.down,
            BTreeMap::from([(api.clone(), "port taken".to_owned())])
        );

        facts.learn_read(BTreeSet::new(), &[]);
        assert!(facts.listening.is_empty(), "a read replaces the ports");
        assert_eq!(facts.down.len(), 1, "a read that names none clears none");

        facts.learn_check(&api, &Ok(3102));
        assert!(facts.down.is_empty());
    }

    #[test]
    fn only_working_workers_count_and_a_blocked_one_frees_its_slot() {
        let state = batch_of(vec![
            (
                "acme-demo-1",
                with_worker(todo(1), WorkerState::Working, None),
            ),
            (
                "acme-demo-2",
                with_worker(todo(2), WorkerState::Blocked, None),
            ),
            (
                "acme-demo-3",
                with_worker(
                    rated(
                        item("acme/demo", 3, "in-review"),
                        "sonnet/high",
                        "standard",
                        None,
                    ),
                    WorkerState::Done,
                    None,
                ),
            ),
            ("acme-demo-4", todo(4)),
            ("acme-demo-5", todo(5)),
        ]);
        let (machines, clones) = (machines(2), clones());
        let places = Places {
            machines: &machines[..1],
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        assert_eq!(places.agents_on(&state, &desktop()), 1);
        let dispatching = placed(&state, &inbox(), places);
        assert_eq!(
            dispatching
                .start
                .iter()
                .map(|start| start.item.clone())
                .collect::<Vec<_>>(),
            vec![item_id("acme-demo-4")],
            "one place of 2 is free"
        );
        assert_eq!(
            dispatching.held,
            vec![(item_id("acme-demo-5"), Held::Machine(desktop()))]
        );
    }

    /// The HUD's HELD · NO FREE MACHINE reads a machine's hold by this line's lead, from the
    /// shared `fixtures/hud-lines.json` (spec §8). An old store's slot line and its batch line
    /// (issue #35: a batch has no agents at once now) are still holds for room.
    #[test]
    fn the_place_lines_are_the_huds() {
        let lines: Value =
            serde_json::from_str(include_str!("../../../fixtures/hud-lines.json")).unwrap();
        assert_eq!(lines["waitsForAPlaceOn"], WAITS_FOR_A_PLACE_ON);
        assert_eq!(lines.get("batchWaits"), None, "issue #35");
        let lead = lines["waitsForAPlaceOn"].as_str().unwrap();
        let machine = Held::Machine(desktop()).next();
        assert_eq!(machine, "waits for a free agent place on Desktop");
        assert!(machine.starts_with(lead));
        for line in [
            machine.as_str(),
            "waits: My iteration in acme/6 runs 3 agents at once",
            "waits: My iteration in acme/6 runs 1 agent at once",
        ] {
            assert!(is_place_line(line) && is_held_line(line) && Held::for_room(line));
        }
        assert!(
            Held::for_room("waits for a free slot (2 agents at once)"),
            "an old store's"
        );
    }

    /// The HUD's HELD · SETUP cell (Decision D1) reads the setup's hold by this line, from the
    /// shared `fixtures/hud-lines.json`; the dispatch writes it as a held line.
    #[test]
    fn the_setup_line_is_the_huds() {
        let lines: Value =
            serde_json::from_str(include_str!("../../../fixtures/hud-lines.json")).unwrap();
        assert_eq!(lines["waitsForTheSetup"], WAITS_FOR_THE_SETUP);
        assert_eq!(Held::Setup.next(), WAITS_FOR_THE_SETUP);
        assert!(is_held_line(WAITS_FOR_THE_SETUP));
    }

    /// The fixture engine reads the window's lines and the hold rule's by these words (its
    /// stand-in for [`holds_now`]), from the shared `fixtures/hud-lines.json`, as
    /// [`is_window_line`] does; the HUD's HELD · USAGE reads `itemViews[id].waits` (Ruling R43).
    #[test]
    fn the_window_lines_are_the_huds() {
        let lines: Value =
            serde_json::from_str(include_str!("../../../fixtures/hud-lines.json")).unwrap();
        assert_eq!(lines["readsTheWindow"], routing::READS_THE_WINDOW);
        assert_eq!(lines["waitsForTheWindowCard"], WAITS_FOR_THE_WINDOW_CARD);
        assert_eq!(lines["waitsForTheWindow"], WAITS_FOR_THE_WINDOW);
        // D16's hold rule, read by the fixture engine's stand-in for `holds_now`.
        assert_eq!(lines["usageAbove"], routing::USAGE_HOLDS_LEAD);
        assert_eq!(lines["usageStartsWait"], routing::USAGE_HOLDS_END);
        // The one-shot calls' hold line ends so (final review I2), read by the fixture engine.
        assert_eq!(
            lines["whenUsageDrops"],
            crate::domain::rules::usage_hold::WHEN_USAGE_DROPS
        );
        assert!(is_window_line(&Held::Usage(95).next()));
        // Issue #96: the new-work rule's line, a usage hold that wakes at its window's reset.
        assert_eq!(lines["newWorkWaits"], routing::NEW_WORK_WAITS_END);
        let new_work = Held::NewWork(80).next();
        assert_eq!(new_work, "usage above 80 % of five hours: new Items wait");
        assert!(is_window_line(&new_work) && Held::for_room(&new_work));
        assert_eq!(routing::usage_hold_threshold(&new_work), Some(80));
        assert_eq!(Held::NewWork(80).usage_above(None), Some(80));
        for key in [
            "readsTheWindow",
            "waitsForTheWindowCard",
            "waitsForTheWindow",
        ] {
            assert!(is_window_line(lines[key].as_str().unwrap()), "{key}");
        }
    }

    #[test]
    fn to_dispatch_takes_todo_items_in_order_with_answered_questions_and_trust() {
        let mut asked = question(Some("acme-demo-9"));
        if let Question::Choice { asked_at, .. } = &mut asked {
            *asked_at = Timestamp::new(ASKED).unwrap();
        }
        let mut state = batch_of(vec![
            ("acme-demo-9", todo(9)),
            ("acme-demo-2", todo(2)),
            ("acme-demo-3", item("acme/demo", 3, "todo")),
            (
                "acme-demo-4",
                rated(
                    item("acme/demo", 4, "blocked"),
                    "sonnet/high",
                    "standard",
                    None,
                ),
            ),
            (
                "acme-api-5",
                rated(item("acme/api", 5, "todo"), "sonnet/high", "standard", None),
            ),
        ]);
        state
            .questions
            .insert(QuestionId::new("acme-demo-9-1").unwrap(), asked);
        let mut trust = crate::domain::repo_asks::trust_question(
            &crate::domain::RepoName::new("acme/api").unwrap(),
            &crate::domain::HostName::new("local").unwrap(),
            std::path::Path::new("/c/api"),
            &Timestamp::new(ASKED).unwrap(),
        );
        trust.ask_again(&Timestamp::new(ASKED).unwrap());
        state
            .questions
            .insert(QuestionId::new("repo-acme-api-1").unwrap(), trust);
        let mut inbox = inbox();

        let dispatching = dispatch(&state, &inbox);
        assert_eq!(dispatching.start, ids(&["acme-demo-2"]));
        assert_eq!(
            dispatching.held,
            vec![
                (item_id("acme-demo-9"), Held::Answer),
                (item_id("acme-api-5"), Held::Untrusted),
            ],
            "the unrated and the blocked Items are neither"
        );

        inbox.insert(
            id("1793534400001-answer-r"),
            answer("acme-demo-9-1", ASKED, "Name", "2026-11-01T11:40:00.000Z"),
        );
        inbox.insert(
            id("1793534400002-answer-t"),
            answer("repo-acme-api-1", ASKED, "Yes", "2026-11-01T11:41:00.000Z"),
        );
        assert_eq!(
            dispatch(&state, &inbox).held,
            vec![(item_id("acme-api-5"), Held::Untrusted)],
            "a trust Yes waits for its entry to be written"
        );
        state.workspace.trusted.insert("acme/api".to_owned());
        let dispatching = dispatch(&state, &inbox);
        assert_eq!(
            dispatching.start,
            ids(&["acme-demo-9", "acme-demo-2", "acme-api-5"]),
            "in the board's order"
        );
    }

    #[test]
    fn a_clarify_parked_item_never_starts() {
        let state = batch_of(vec![("acme-demo-1", todo(1)), ("acme-demo-2", todo(2))]);
        let parked = BTreeSet::from([item_id("acme-demo-1")]);
        let dispatching = dispatch_with(&state, &inbox(), &parked);
        assert_eq!(dispatching.start, ids(&["acme-demo-2"]));
        assert_eq!(dispatching.held, Vec::new(), "its next says parked already");
    }

    #[test]
    fn an_item_with_a_live_worker_is_not_dispatched_again() {
        let mut starting = todo(1);
        starting.worker = Some(Worker {
            state: WorkerState::Working,
            port: None,
            id: None,
            session_id: None,
            host: None,
            last_result: None,
            resumed: false,
            delivered: false,
            role: None,
            pending: None,
            held: false,
            blocked_after_deny: false,
            conflict: None,
            last_message: None,
            escalated: false,
            granted: false,
            window_held: false,
            try_began: None,
            pr_text: None,
            fix_turn: None,
            resume_turn: None,
            answers_at_qa: false,
            start_unconfirmed: false,
        });
        let state = batch_of(vec![
            ("acme-demo-1", starting),
            (
                "acme-demo-2",
                with_worker(todo(2), WorkerState::Blocked, None),
            ),
            ("acme-demo-3", todo(3)),
        ]);
        let dispatching = dispatch(&state, &inbox());
        assert_eq!(dispatching.start, ids(&["acme-demo-3"]));
        let (next, work) = dispatch_again(
            &state,
            &inbox(),
            &DispatchFacts {
                parked: &BTreeSet::new(),
                ports: &PortFacts::default(),
                guarded: None,
                window: None,
                now: &at(NOW),
                places: crate::domain::dispatch::Places::NONE,
            },
        )
        .unwrap();
        assert_eq!(
            work,
            vec![
                Work::Dispatch {
                    item: item_id("acme-demo-3"),
                    port: None,
                    stored: None,
                    orphan: false,
                    kind: StartKind::First
                },
                Work::Claim {
                    item: item_id("acme-demo-3"),
                    key: crate::domain::IssueKey {
                        repo: crate::domain::RepoName::new("acme/demo").unwrap(),
                        number: 3,
                    },
                    beside: crate::domain::claim::BesideOthers::Ask,
                }
            ]
        );
        // Dispatched once: the next commit starts it no more.
        assert_eq!(
            dispatch_again(
                &next,
                &inbox(),
                &DispatchFacts {
                    parked: &BTreeSet::new(),
                    ports: &PortFacts::default(),
                    guarded: None,
                    window: None,
                    now: &at(NOW),
                    places: crate::domain::dispatch::Places::NONE,
                },
            ),
            None
        );
    }

    /// I5: the dispatch hands on the id of the Worker the Item had, which its new Worker
    /// overwrites, so the one rule never adopts the Item's own earlier row.
    #[test]
    fn a_dispatch_hands_on_the_items_earlier_worker_id() {
        let mut ended = with_worker(todo(1), WorkerState::Done, None);
        if let Some(worker) = ended.worker.as_mut() {
            worker.id = Some("fake-old1".to_owned());
        }
        let state = batch_of(vec![("acme-demo-1", ended)]);
        let (next, work) = dispatch_again(
            &state,
            &inbox(),
            &DispatchFacts {
                parked: &BTreeSet::new(),
                ports: &PortFacts::default(),
                guarded: None,
                window: None,
                now: &at(NOW),
                places: crate::domain::dispatch::Places::NONE,
            },
        )
        .unwrap();
        assert_eq!(
            work,
            vec![
                Work::Dispatch {
                    item: item_id("acme-demo-1"),
                    port: None,
                    stored: Some("fake-old1".to_owned()),
                    orphan: false,
                    kind: StartKind::First
                },
                Work::Claim {
                    item: item_id("acme-demo-1"),
                    key: crate::domain::IssueKey {
                        repo: crate::domain::RepoName::new("acme/demo").unwrap(),
                        number: 1,
                    },
                    beside: crate::domain::claim::BesideOthers::Ask,
                }
            ]
        );
        assert_eq!(
            next.items[&item_id("acme-demo-1")]
                .worker
                .as_ref()
                .unwrap()
                .id,
            None
        );
    }

    fn on_research(n: u32) -> Item {
        rated(
            item("acme/demo", n, "todo"),
            "sonnet/high",
            "hand-off",
            None,
        )
    }

    fn needs_design(n: u32) -> Item {
        let mut design = todo(n);
        if let Some(rating) = design.rating.as_mut() {
            rating.design = Design::Needed;
        }
        design
    }

    fn agent_start(item: &str, role: Role) -> Start {
        Start {
            item: item_id(item),
            host: None,
            port: None,
            kind: StartKind::Agent { role },
        }
    }

    /// `state` with a route `choice` of `item` asked as `<item>-<k>` and, in `inbox`,
    /// answered `answer_text` by the doc `doc`.
    fn route_answered(
        state: &mut HudState,
        inbox: &mut BTreeMap<InboxId, InboxDoc>,
        item: &str,
        k: u32,
        answer_text: &str,
    ) {
        let route = crate::domain::design::route_choice(
            &state.items[&item_id(item)],
            &item_id(item),
            &Timestamp::new(ASKED).unwrap(),
        );
        let qid = format!("{item}-{k}");
        state
            .questions
            .insert(QuestionId::new(qid.as_str()).unwrap(), route);
        inbox.insert(
            id(&format!("179353440000{k}-answer-r")),
            answer(&qid, ASKED, answer_text, "2026-11-01T11:40:00.000Z"),
        );
    }

    fn agents_dispatch(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Dispatching {
        dispatch_with(
            &with_rows(state, agents_rows()),
            &crate::domain::examples::agents_inbox(inbox),
            &BTreeSet::new(),
        )
    }

    /// [`agents_dispatch`] on Desktop alone, with `agents` agents at once and acme/demo's clone.
    fn agents_on_desktop(state: &HudState, agents: u8) -> Dispatching {
        let (machines, clones) = (machines(agents), clones());
        placed(
            &with_rows(state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox()),
            Places {
                machines: &machines[..1],
                clones: &clones,
                whole: None,
                failed: &[],
                idle: &[],
            },
        )
    }

    /// A working Research session holds a place as a Worker does: on a machine of one agent at
    /// once the next Item waits for a free place. (Its Max starts half went with the caps,
    /// user-flow P3, R3.)
    #[test]
    fn an_agent_counts_a_start_and_a_slot_while_working() {
        let mut cause = on_research(1);
        cause.worker = Some(Worker::agent(Role::Cause));
        let state = batch_of(vec![
            ("acme-demo-1", cause),
            ("acme-demo-2", todo(2)),
            ("acme-demo-3", todo(3)),
        ]);
        let slots = agents_on_desktop(&state, 1);
        assert_eq!(slots.start, Vec::new());
        assert_eq!(
            slots.held[0],
            (item_id("acme-demo-2"), Held::Machine(desktop()))
        );
    }

    /// D23: after the gate's Yes the Research session starts in dispatch order, under the same
    /// place check as a Worker: one place of two is taken, so the Agent takes the other and the
    /// Item after it waits.
    #[test]
    fn after_yes_the_research_session_starts_in_dispatch_order_under_the_slot_check() {
        let state = batch_of(vec![
            (
                "acme-demo-1",
                with_worker(todo(1), WorkerState::Working, None),
            ),
            ("acme-demo-2", on_research(2)),
            ("acme-demo-3", todo(3)),
        ]);
        let dispatching = agents_on_desktop(&state, 2);
        assert_eq!(
            dispatching.start,
            vec![Start {
                host: Some(desktop()),
                ..agent_start("acme-demo-2", Role::Cause)
            }]
        );
        assert_eq!(
            dispatching.held,
            vec![(item_id("acme-demo-3"), Held::Machine(desktop()))]
        );
        let (machines, clones) = (machines(2), clones());
        let (next, work) = dispatch_again(
            &state,
            &inbox(),
            &DispatchFacts {
                parked: &BTreeSet::new(),
                ports: &PortFacts::default(),
                guarded: None,
                window: None,
                now: &at(NOW),
                places: Places {
                    machines: &machines[..1],
                    clones: &clones,
                    whole: None,
                    failed: &[],
                    idle: &[],
                },
            },
        )
        .unwrap();
        assert_eq!(
            work,
            vec![Work::Dispatch {
                item: item_id("acme-demo-2"),
                port: None,
                stored: None,
                orphan: false,
                kind: StartKind::Agent { role: Role::Cause }
            }]
        );
        assert_eq!(
            next.items[&item_id("acme-demo-2")].worker,
            Some(Worker {
                host: Some(desktop()),
                ..Worker::agent(Role::Cause)
            }),
            "the role is written before any fill"
        );
    }

    /// 2C-U8: an Agent takes no port and starts no dev server: with every Worker port
    /// listening, or the repository's dev server down, the Research session still starts, with no
    /// port, while a Worker of the same repository is held.
    #[test]
    fn an_agent_takes_no_port_and_no_serve() {
        let state = batch_of(vec![
            ("acme-demo-1", on_research(1)),
            ("acme-demo-2", todo(2)),
        ]);
        let state = with_rows(&state, merged(agents_rows(), dev_rows(4110)));
        let busy = PortFacts {
            listening: (4110..4126).collect(),
            ..PortFacts::default()
        };
        let down = PortFacts {
            down: BTreeMap::from([(
                crate::domain::RepoName::new("acme/demo").unwrap(),
                "exit 1".to_owned(),
            )]),
            ..PortFacts::default()
        };
        for (ports, held) in [
            (&busy, Held::Port),
            (&down, Held::DevServer("exit 1".to_owned())),
        ] {
            let dispatching = to_dispatch(
                &state,
                &inbox(),
                &DispatchFacts {
                    parked: &BTreeSet::new(),
                    ports,
                    guarded: None,
                    window: None,
                    now: &at(NOW),
                    places: crate::domain::dispatch::Places::NONE,
                },
            );
            assert_eq!(
                dispatching.start,
                vec![agent_start("acme-demo-1", Role::Cause)]
            );
            assert_eq!(dispatching.held, vec![(item_id("acme-demo-2"), held)]);
        }
    }

    /// A request Item on Research needs no issue (P4 Task 7): its session starts; only Post as
    /// a comment needs one.
    #[test]
    fn a_request_item_on_research_starts_its_session() {
        let state = batch_of(vec![(
            "acme-demo-req-1",
            rated(
                request("acme/demo", 1, "Find why the export fails"),
                "sonnet/high",
                "hand-off",
                None,
            ),
        )]);
        let (next, work) = dispatch_again(
            &state,
            &inbox(),
            &DispatchFacts {
                parked: &BTreeSet::new(),
                ports: &PortFacts::default(),
                guarded: None,
                window: None,
                now: &at(NOW),
                places: crate::domain::dispatch::Places::NONE,
            },
        )
        .unwrap();
        assert!(
            matches!(
                work.as_slice(),
                [Work::Dispatch { item, kind: StartKind::Agent { role: Role::Cause }, .. }]
                    if item.as_str() == "acme-demo-req-1"
            ),
            "{work:?}"
        );
        assert_eq!(next.items[&item_id("acme-demo-req-1")].class, Class::Todo);
    }

    /// An open route holds its Item and starts no design Agent; a Research Item that reported
    /// is neither started nor held (no second session). Generate answered starts the design
    /// Agent; its pick asked holds the Item again; an existing design's URL starts the
    /// Item's own Worker.
    #[test]
    fn an_open_route_holds_the_item_and_starts_no_agent() {
        let mut state = batch_of(vec![
            ("acme-demo-1", needs_design(1)),
            ("acme-demo-2", on_research(2)),
        ]);
        let route = crate::domain::design::route_choice(
            &state.items[&item_id("acme-demo-1")],
            &item_id("acme-demo-1"),
            &Timestamp::new(ASKED).unwrap(),
        );
        state
            .questions
            .insert(QuestionId::new("acme-demo-1-1").unwrap(), route);
        state
            .items
            .get_mut(&item_id("acme-demo-2"))
            .unwrap()
            .research = Some(crate::domain::research::Research {
            report: Some(crate::domain::research::Report {
                question: "Why does checkout fail?".to_owned(),
                findings: vec!["A null card id.".to_owned()],
                evidence: Vec::new(),
                next: Vec::new(),
            }),
            ..crate::domain::research::Research::default()
        });
        let dispatching = agents_dispatch(&state, &inbox());
        assert_eq!(dispatching.start, Vec::new());
        assert_eq!(
            dispatching.held,
            vec![(item_id("acme-demo-1"), Held::Answer)]
        );
        let mut inbox = inbox();
        route_answered(&mut state, &mut inbox, "acme-demo-1", 1, GENERATE);
        assert_eq!(
            agents_dispatch(&state, &inbox).start,
            vec![agent_start("acme-demo-1", Role::Design)]
        );
        let pick = crate::domain::design::pick_choice(
            &state.items[&item_id("acme-demo-1")],
            &item_id("acme-demo-1"),
            &crate::domain::design::Proposals::Artboards {
                artifact: "https://example.test/d1".to_owned(),
                names: vec!["Cards".to_owned()],
            },
            1,
            &Timestamp::new(ASKED).unwrap(),
        );
        state
            .questions
            .insert(QuestionId::new("acme-demo-1-2").unwrap(), pick);
        assert_eq!(
            agents_dispatch(&state, &inbox).held[0],
            (item_id("acme-demo-1"), Held::Answer)
        );
        state
            .questions
            .remove(&QuestionId::new("acme-demo-1-2").unwrap());
        route_answered(
            &mut state,
            &mut inbox,
            "acme-demo-1",
            3,
            "https://example.test/d",
        );
        assert_eq!(agents_dispatch(&state, &inbox).start, ids(&["acme-demo-1"]));
    }

    /// Ruling 2C-P4: `design: needed` under a Setup without a design check reads as
    /// `none`: a Generate answer starts no design Agent, the Item's own Worker starts.
    #[test]
    fn a_needed_design_without_design_check_dispatches_as_none() {
        let mut state = batch_of(vec![("acme-demo-1", needs_design(1))]);
        let mut inbox = inbox();
        route_answered(&mut state, &mut inbox, "acme-demo-1", 1, GENERATE);
        let dispatching = dispatch(&state, &inbox);
        assert_eq!(dispatching.start, ids(&["acme-demo-1"]));
        assert_eq!(dispatching.held, Vec::new());
        // Nor does it wait for the gate for a design Agent before the Yes.
        inbox.remove(&id("1793534400000-answer-g"));
        let before = super::before_the_gate(&state, &inbox);
        assert_eq!(before.items[&item_id("acme-demo-1")].next, None);
        let with_check = super::before_the_gate(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
        );
        assert_eq!(
            with_check.items[&item_id("acme-demo-1")].next.as_deref(),
            Some(crate::domain::design::DESIGN_WAITS_FOR_GATE)
        );
    }

    /// Before the Yes, the gate's wait never hides another `next`: a Research Item that
    /// waits for an answer to its rating `choice` keeps "waits for your answer" (and the
    /// line a later step writes, such as the Research read's); with none it waits for the
    /// gate.
    #[test]
    fn before_the_gate_keeps_a_wait_for_the_users_answer() {
        let mut waiting = on_research(1);
        waiting.next = Some(WAITS_FOR_ANSWER.to_owned());
        let mut reading = on_research(2);
        reading.next = Some("research: reading the issue's comments".to_owned());
        let state = batch_of(vec![
            ("acme-demo-1", waiting),
            ("acme-demo-2", reading),
            ("acme-demo-3", on_research(3)),
        ]);
        let mut inbox = inbox();
        inbox.remove(&id("1793534400000-answer-g"));

        let next = super::before_the_gate(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
        );

        let nexts: Vec<Option<&str>> = ["acme-demo-1", "acme-demo-2", "acme-demo-3"]
            .iter()
            .map(|item| next.items[&item_id(item)].next.as_deref())
            .collect();
        assert_eq!(
            nexts,
            [
                Some(WAITS_FOR_ANSWER),
                Some("research: reading the issue's comments"),
                Some(crate::domain::research::RESEARCH_WAITS_FOR_GATE),
            ]
        );
    }

    /// The Task 6 review (Minor): a parked Item no longer waits for the gate (the plan marks
    /// it parked): its gate line goes, as the dispatch drops its held lines.
    #[test]
    fn before_the_gate_clears_its_lines_on_a_parked_item() {
        let mut parked = on_research(1);
        parked.next = Some(crate::domain::research::RESEARCH_WAITS_FOR_GATE.to_owned());
        let mut state = batch_of(vec![
            ("acme-demo-1", parked),
            ("acme-demo-2", on_research(2)),
        ]);
        let asked = doc_question(&json!({
            "kind": "choice", "item": "acme-demo-1", "repo": null,
            "question": "Which column first?", "recommended": "Name", "evidence": "src/a.ts:1",
            "options": ["Name", "Date"], "draft": null, "askedAt": ASKED
        }));
        state
            .questions
            .insert(QuestionId::new("acme-demo-1-1").unwrap(), asked);
        let mut inbox = inbox();
        inbox.remove(&id("1793534400000-answer-g"));
        let mut clarify = answer("acme-demo-1-1", ASKED, "", "2026-11-01T11:40:00.000Z");
        if let InboxDoc::Answer { clarify: c, .. } = &mut clarify {
            *c = true;
        }
        inbox.insert(id("1793534400100-answer-c"), clarify);

        let next = super::before_the_gate(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
        );

        assert_eq!(next.items[&item_id("acme-demo-1")].next, None);
        assert_eq!(
            next.items[&item_id("acme-demo-2")].next.as_deref(),
            Some(crate::domain::research::RESEARCH_WAITS_FOR_GATE)
        );
    }

    #[test]
    fn an_in_review_items_port_stays_held_and_a_blocked_ones_is_free() {
        let mut in_review = with_worker(todo(1), WorkerState::Done, Some(4110));
        in_review.class = Class::InReview;
        let mut blocked = with_worker(todo(2), WorkerState::Failed, Some(4111));
        blocked.class = Class::Blocked;
        let state = batch_of(vec![
            ("acme-demo-1", in_review),
            ("acme-demo-2", blocked),
            ("acme-demo-3", todo(3)),
        ]);
        let state = with_rows(&state, dev_rows(4110));
        let dispatching = to_dispatch(
            &state,
            &inbox(),
            &DispatchFacts {
                parked: &BTreeSet::new(),
                ports: &PortFacts::default(),
                guarded: None,
                window: None,
                now: &at(NOW),
                places: crate::domain::dispatch::Places::NONE,
            },
        );
        assert_eq!(
            dispatching.start,
            vec![Start {
                item: item_id("acme-demo-3"),
                host: None,
                port: Some(4111),
                kind: StartKind::First
            }]
        );
    }

    /// Task 15 review: a poll's Changed carry of an `in-review` row keeps its ended Worker
    /// and PR, so its port stays held, and a new Item takes the next one.
    #[test]
    fn a_changed_carry_of_an_in_review_row_keeps_its_worker_and_port() {
        use crate::domain::carry::{CarryMode, carry};
        let mut in_review = with_worker(todo(1), WorkerState::Done, Some(4110));
        in_review.class = Class::InReview;
        let live = batch_of(vec![("acme-demo-1", in_review), ("acme-demo-2", todo(2))]);
        let live = with_rows(&live, dev_rows(4110));
        // The board's fresh rows: the same Items, no Worker on them.
        let mut fresh = live.clone();
        for item in fresh.items.values_mut() {
            item.worker = None;
            item.pr = None;
        }
        let carried = carry(
            fresh,
            &live,
            &BTreeMap::new(),
            &BTreeSet::new(),
            &inbox(),
            CarryMode::Live,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        let kept = &carried.items[&item_id("acme-demo-1")];
        assert_eq!(kept.worker, live.items[&item_id("acme-demo-1")].worker);
        assert_eq!(kept.pr, live.items[&item_id("acme-demo-1")].pr);
        // A board that now reads the Item closed carries none of it; `blocked` is no close
        // (review of Bug A): the open PR's Worker and port stay.
        let mut with_pr = live.clone();
        with_pr.items.get_mut(&item_id("acme-demo-1")).unwrap().pr = Some(
            serde_json::from_value(json!({"number": 6, "review": null,
                "gates": ["na", "na", "na", "na"]}))
            .unwrap(),
        );
        let mut blocked = with_pr.clone();
        for item in blocked.items.values_mut() {
            item.worker = None;
            item.pr = None;
        }
        blocked
            .items
            .get_mut(&item_id("acme-demo-1"))
            .unwrap()
            .class = Class::Blocked;
        let kept_blocked = carry(
            blocked,
            &with_pr,
            &BTreeMap::new(),
            &BTreeSet::new(),
            &inbox(),
            CarryMode::Live,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        let kept = &kept_blocked.items[&item_id("acme-demo-1")];
        let was = &with_pr.items[&item_id("acme-demo-1")];
        assert_eq!(
            (kept.class, &kept.worker, &kept.pr),
            (Class::InReview, &was.worker, &was.pr)
        );
        // The board reads the issue skipped (a `done` row waits for the PR read, Ruling 3A-P3): the Run's in-review Item, its PR and Worker
        // included, takes the board's word.
        for class in [Class::Skipped] {
            let mut closed = with_pr.clone();
            for item in closed.items.values_mut() {
                item.worker = None;
                item.pr = None;
            }
            closed.items.get_mut(&item_id("acme-demo-1")).unwrap().class = class;
            let carried = carry(
                closed,
                &with_pr,
                &BTreeMap::new(),
                &BTreeSet::new(),
                &inbox(),
                CarryMode::Live,
                &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            );
            let row = &carried.items[&item_id("acme-demo-1")];
            assert!(
                row.worker.is_none() && row.pr.is_none(),
                "{class:?} keeps no Worker"
            );
        }
        let dispatching = to_dispatch(
            &carried,
            &inbox(),
            &DispatchFacts {
                parked: &BTreeSet::new(),
                ports: &PortFacts::default(),
                guarded: None,
                window: None,
                now: &at(NOW),
                places: crate::domain::dispatch::Places::NONE,
            },
        );
        assert_eq!(
            dispatching.start,
            vec![Start {
                item: item_id("acme-demo-2"),
                host: None,
                port: Some(4111),
                kind: StartKind::First
            }]
        );
    }

    #[test]
    fn a_repository_whose_dev_server_is_down_holds_its_items_with_the_reason() {
        let state = batch_of(vec![("acme-demo-1", todo(1))]);
        let ports = PortFacts {
            down: BTreeMap::from([(
                crate::domain::RepoName::new("acme/demo").unwrap(),
                "exited 1: Cannot find module".to_owned(),
            )]),
            ..PortFacts::default()
        };
        let facts = DispatchFacts {
            parked: &BTreeSet::new(),
            ports: &ports,
            guarded: None,
            window: None,
            now: &at(NOW),
            places: crate::domain::dispatch::Places::NONE,
        };
        let (next, work) = dispatch_again(&state, &inbox(), &facts).unwrap();
        assert_eq!(work, Vec::new());
        assert_eq!(
            next.items[&item_id("acme-demo-1")].next.as_deref(),
            Some("dev server did not start: exited 1: Cannot find module; `retry` tries again")
        );
    }

    #[test]
    fn the_lowest_free_port_is_taken_and_a_listening_one_is_busy() {
        let setup = crate::domain::examples::setup_with(dev_rows(4110));
        assert_eq!(free_port(&setup, &[], &BTreeSet::new()), Some(4110));
        assert_eq!(
            free_port(&setup, &[4110], &BTreeSet::from([4111])),
            Some(4112)
        );
        let all: Vec<u16> = (4110..4126).collect();
        assert_eq!(free_port(&setup, &all, &BTreeSet::new()), None);
        assert_eq!(
            free_port(&ResolvedSetup::defaults(), &[], &BTreeSet::new()),
            None
        );
    }

    /// The design check is the Setup's row: a `design: needed` Item takes the design route
    /// only when the check is on; the default Setup has none, and a row with the check off
    /// takes none either (Ruling 2C-P4).
    #[test]
    fn the_design_check_comes_from_the_setup() {
        let state = batch_of(vec![("acme-demo-1", needs_design(1))]);
        let item = &state.items[&item_id("acme-demo-1")];
        assert!(!super::takes_the_design_route(&state, &inbox(), item));
        let mut checked = inbox();
        crate::domain::examples::set_flows(
            &mut checked,
            "acme/demo",
            json!({"design": {"check": true, "system": "acme-ui"}}),
        );
        assert!(super::takes_the_design_route(&state, &checked, item));
        let mut off = inbox();
        crate::domain::examples::set_flows(
            &mut off,
            "acme/demo",
            json!({"design": {"check": false, "system": "acme-ui"}}),
        );
        assert!(!super::takes_the_design_route(&state, &off, item));
    }

    /// The dev server is the Setup's row: a Setup with one gives a start its Worker port and
    /// makes a `QA:` line wait for the server; the default Setup runs none.
    #[test]
    fn the_dev_server_comes_from_the_setup() {
        let state = batch_of(vec![("acme-demo-1", todo(1))]);
        let item = &state.items[&item_id("acme-demo-1")];
        let ports = PortFacts::default();
        assert_eq!(super::start_port(&state, &inbox(), item, &ports), Ok(None));
        assert!(!super::runs_a_dev_server(&state, &inbox(), item, "abc1234"));
        let served = with_rows(&state, dev_rows(4120));
        assert_eq!(
            super::start_port(&served, &inbox(), item, &ports),
            Ok(Some(4120))
        );
        assert!(super::runs_a_dev_server(&served, &inbox(), item, "abc1234"));
    }

    /// Issue #7: a repository whose only dev server is a Part's gives a start its Worker port
    /// from the Part's Worker ports, and its QA waits for the Part's server when the change
    /// touches the Part (`Item.changedPaths` at the QA's commit), not when it touches none.
    #[test]
    fn a_parts_dev_server_gives_a_start_its_port_and_serves_the_qa_of_its_change() {
        let state = batch_of(vec![("acme-demo-1", todo(1))]);
        let state = with_rows(
            &state,
            json!({"parts": [{"path": "packages/ui", "checks": [],
                "devServer": {"command": "node server.mjs", "port": 6006, "workerPorts": 6106}}]}),
        );
        let ports = PortFacts::default();
        let mut item = state.items[&item_id("acme-demo-1")].clone();

        assert_eq!(
            super::start_port(&state, &inbox(), &item, &ports),
            Ok(Some(6106))
        );
        item.changed_paths = Some(crate::domain::item::ChangedPaths {
            sha: "abc1234def56".to_owned(),
            paths: vec!["packages/ui/Button.tsx".to_owned()],
        });
        assert!(super::runs_a_dev_server(&state, &inbox(), &item, "abc1234"));
        assert_eq!(
            super::qa_parts(&state, &inbox(), &item, "abc1234"),
            vec!["packages/ui"]
        );
        item.changed_paths = Some(crate::domain::item::ChangedPaths {
            sha: "abc1234def56".to_owned(),
            paths: vec!["README.md".to_owned()],
        });
        assert!(!super::runs_a_dev_server(
            &state,
            &inbox(),
            &item,
            "abc1234"
        ));
        assert!(
            super::runs_a_dev_server(&state, &inbox(), &item, "fff9999"),
            "another commit's change is not read: every Part's server"
        );
    }

    /// Plan 2B Task 6 review: a start outside the dispatch (a message's branch Worker) takes
    /// the lowest Worker port no other Item holds and nothing listens on.
    #[test]
    fn a_start_port_skips_the_ports_other_items_hold() {
        let state = batch_of(vec![
            (
                "acme-demo-1",
                with_worker(todo(1), WorkerState::Working, Some(4110)),
            ),
            ("acme-demo-2", todo(2)),
        ]);
        let state = with_rows(&state, dev_rows(4110));
        let ports = PortFacts {
            listening: BTreeSet::from([4111]),
            ..PortFacts::default()
        };

        let port = super::start_port(
            &with_rows(&state, dev_rows(4110)),
            &inbox(),
            &todo(2),
            &ports,
        );

        assert_eq!(port, Ok(Some(4112)));
    }

    #[test]
    fn a_start_port_with_none_free_is_held_for_a_port() {
        let state = batch_of(vec![("acme-demo-2", todo(2))]);
        let ports = PortFacts {
            listening: (4110..4126).collect(),
            ..PortFacts::default()
        };

        let port = super::start_port(
            &with_rows(&state, dev_rows(4110)),
            &inbox(),
            &todo(2),
            &ports,
        );

        assert_eq!(port, Err(Held::Port));
    }

    /// The review's Important 1: a repository whose dev server is down holds the start.
    #[test]
    fn a_start_port_of_a_repository_whose_dev_server_is_down_is_held() {
        let state = batch_of(vec![("acme-demo-2", todo(2))]);
        let ports = PortFacts {
            down: BTreeMap::from([(
                crate::domain::RepoName::new("acme/demo").unwrap(),
                "exit 1".to_owned(),
            )]),
            ..PortFacts::default()
        };

        let port = super::start_port(
            &with_rows(&state, dev_rows(4110)),
            &inbox(),
            &todo(2),
            &ports,
        );

        assert_eq!(port, Err(Held::DevServer("exit 1".to_owned())));
    }

    #[test]
    fn a_dev_server_workflow_gives_each_start_its_own_port_or_holds_it() {
        let state = batch_of(vec![
            (
                "acme-demo-1",
                with_worker(todo(1), WorkerState::Blocked, Some(4110)),
            ),
            ("acme-demo-2", todo(2)),
            ("acme-demo-3", todo(3)),
        ]);
        let state = with_rows(&state, dev_rows(4110));
        let ports = PortFacts {
            listening: (4112..4126).collect(),
            ..PortFacts::default()
        };
        let dispatching = to_dispatch(
            &state,
            &inbox(),
            &DispatchFacts {
                parked: &BTreeSet::new(),
                ports: &ports,
                guarded: None,
                window: None,
                now: &at(NOW),
                places: crate::domain::dispatch::Places::NONE,
            },
        );
        assert_eq!(
            dispatching.start,
            vec![Start {
                item: item_id("acme-demo-2"),
                host: None,
                port: Some(4111),
                kind: StartKind::First
            }]
        );
        assert_eq!(dispatching.held, vec![(item_id("acme-demo-3"), Held::Port)]);
    }

    #[test]
    fn the_run_waits_when_every_open_item_waits_on_the_user() {
        let mut asked = question(Some("acme-demo-1"));
        if let Question::Choice { asked_at, .. } = &mut asked {
            *asked_at = Timestamp::new(ASKED).unwrap();
        }
        let mut state = batch_of(vec![("acme-demo-1", todo(1))]);
        if let Some(run) = state.workspace.last_mut() {
            run.state = BatchState::Open;
        }
        state
            .questions
            .insert(QuestionId::new("acme-demo-1-1").unwrap(), asked);
        let (next, work) = dispatch_again(
            &state,
            &inbox(),
            &DispatchFacts {
                parked: &BTreeSet::new(),
                ports: &PortFacts::default(),
                guarded: None,
                window: None,
                now: &at(NOW),
                places: crate::domain::dispatch::Places::NONE,
            },
        )
        .unwrap();
        assert_eq!(work, Vec::new());
        assert_eq!(next.workspace.last().unwrap().state, BatchState::Open);
        assert_eq!(
            next.items[&item_id("acme-demo-1")].next.as_deref(),
            Some("waits for your answer")
        );
    }

    #[test]
    fn nothing_is_dispatched_before_the_gates_yes() {
        let state = batch_of(vec![("acme-demo-1", todo(1))]);
        let mut inbox = inbox();
        inbox.remove(&id("1793534400000-answer-g"));
        let facts = DispatchFacts {
            parked: &BTreeSet::new(),
            ports: &PortFacts::default(),
            guarded: None,
            window: None,
            now: &at(NOW),
            places: crate::domain::dispatch::Places::NONE,
        };
        assert_eq!(dispatch_again(&state, &inbox, &facts), None);
        assert_eq!(to_dispatch(&state, &inbox, &facts), Dispatching::default());
        let _ = NOW;
    }

    // Plan 3B Task 5: a gate per Item (Ruling 3B-P4).

    /// [`batch_of`] whose gate `run-1` lists `listed` alone (Plan 3B).
    fn run_listing(items: Vec<(&str, Item)>, listed: &[&str]) -> HudState {
        let mut state = batch_of(items);
        if let Some(Question::Confirm { items, .. }) = state.questions.get_mut(&qid("run-1")) {
            *items = Some(listed.iter().map(|id| item_id(id)).collect());
        }
        state
    }

    /// [`inbox`] with a taken `repoSettings` doc of acme/demo that an older HUD wrote with
    /// `newItems: <gating>`, which the engine reads and drops (R32): the batch's rule decides.
    fn new_items(gating: &str) -> BTreeMap<InboxId, InboxDoc> {
        let mut inbox = inbox();
        inbox.insert(
            id("1793534400100-settings-r"),
            doc(
                &json!({"kind": "repoSettings", "repo": "acme/demo", "newItems": gating,
                "at": NOW, "doneAt": NOW, "note": null}),
            ),
        );
        inbox
    }

    fn qid(text: &str) -> crate::domain::QuestionId {
        crate::domain::QuestionId::new(text).unwrap()
    }

    /// The batch's `newItems: start` (spec §5.4): a rated `todo` Item the first card did not
    /// list starts as an admitted one does, whatever the repository's old `newItems` says.
    #[test]
    fn under_new_items_start_a_new_item_starts_without_a_card() {
        let mut state = run_listing(
            vec![("acme-demo-1", todo(1)), ("acme-demo-2", todo(2))],
            &["acme-demo-1"],
        );
        state.workspace.live_mut().unwrap().new_items = crate::domain::workspace::NewItems::Start;
        let dispatching = dispatch(&state, &new_items("gate"));
        assert_eq!(
            dispatching
                .start
                .iter()
                .map(|start| start.item.as_str())
                .collect::<Vec<_>>(),
            ["acme-demo-1", "acme-demo-2"]
        );
        assert_eq!(dispatching.held, vec![]);
    }

    /// A read in flight on an Item a gate holds keeps its line: the Research read's result
    /// and the On Hold step's clear look for it (the fix round of Task 5).
    #[test]
    fn a_read_in_flight_is_not_overwritten_by_the_gates_hold() {
        let mut reading = on_research(1);
        reading.next = Some(crate::domain::research::RESEARCH_READING.to_owned());
        let mut depends = todo(2);
        depends.next = Some(crate::domain::hold::DEPENDS_READING.to_owned());
        let state = run_listing(
            vec![
                ("acme-demo-1", reading),
                ("acme-demo-2", depends),
                ("acme-demo-3", todo(3)),
            ],
            &[],
        );
        let dispatching = dispatch(&state, &new_items("gate"));
        assert_eq!(dispatching.start, vec![]);
        assert_eq!(
            dispatching.held,
            vec![
                (
                    item_id("acme-demo-1"),
                    Held::ReportRead(crate::domain::research::RESEARCH_READING.to_owned())
                ),
                (
                    item_id("acme-demo-2"),
                    Held::OnHoldStep(crate::domain::hold::DEPENDS_READING.to_owned())
                ),
                (
                    item_id("acme-demo-3"),
                    Held::Gate(crate::domain::start_card::WAITS_FOR_A_GATE)
                ),
            ]
        );
    }

    /// `newItems: gate`: a rated `todo` Item no gate lists waits for a later gate, and a
    /// left-out one stays out; neither holds a slot.
    #[test]
    fn under_new_items_gate_a_new_item_waits_for_a_later_gate() {
        let state = run_listing(
            vec![
                ("acme-demo-1", todo(1)),
                ("acme-demo-2", todo(2)),
                ("acme-demo-3", todo(3)),
            ],
            &["acme-demo-1", "acme-demo-3"],
        );
        let mut inbox = new_items("gate");
        inbox.insert(
            id("1793534400000-answer-g"),
            doc(
                &json!({"kind": "answer", "question": "run-1", "questionAskedAt": ASKED,
                "answer": "Yes", "leftOut": ["acme-demo-3"], "attachments": [],
                "at": "2026-11-01T11:30:00.000Z", "doneAt": "2026-11-01T11:30:00.000Z",
                "note": null}),
            ),
        );
        let dispatching = dispatch(&state, &inbox);
        assert_eq!(
            dispatching
                .start
                .iter()
                .map(|start| start.item.as_str())
                .collect::<Vec<_>>(),
            ["acme-demo-1"]
        );
        assert_eq!(
            dispatching.held,
            vec![
                (
                    item_id("acme-demo-2"),
                    Held::Gate(crate::domain::start_card::WAITS_FOR_A_GATE)
                ),
                (
                    item_id("acme-demo-3"),
                    Held::Gate(crate::domain::start_card::LEFT_OUT)
                ),
            ]
        );
        let (next, _) = dispatch_again(
            &state,
            &inbox,
            &DispatchFacts {
                parked: &BTreeSet::new(),
                ports: &PortFacts::default(),
                guarded: None,
                window: None,
                now: &at(NOW),
                places: crate::domain::dispatch::Places::NONE,
            },
        )
        .unwrap();
        assert_eq!(
            next.items[&item_id("acme-demo-2")].next.as_deref(),
            Some("waits for the gate's Yes")
        );
        assert_eq!(
            next.items[&item_id("acme-demo-3")].next.as_deref(),
            Some("left out at the gate")
        );
    }

    // User-flow P3 Task 7: agents at once per machine and per batch.

    fn desktop() -> HostName {
        HostName::new("Desktop").unwrap()
    }

    fn laptop() -> HostName {
        HostName::new("Laptop").unwrap()
    }

    /// Desktop then Laptop, each with `agents` agents at once, both up.
    fn machines(agents: u8) -> Vec<Machine> {
        [desktop(), laptop()]
            .into_iter()
            .map(|name| Machine {
                name,
                agents_at_once: agents,
                up: true,
                ticked: true,
                account: AccountFit::Same,
                low: None,
            })
            .collect()
    }

    /// acme/demo's clone on both machines, Desktop's first.
    fn clones() -> Vec<CloneCandidate> {
        [desktop(), laptop()]
            .into_iter()
            .map(|host| CloneCandidate {
                repo: RepoName::new("acme/demo").unwrap(),
                folder: "demo".to_owned(),
                host,
            })
            .collect()
    }

    /// [`super::to_dispatch`] of `state` (its batch's agents at once `inbox`'s) under `places`.
    fn placed(
        state: &HudState,
        inbox: &BTreeMap<InboxId, InboxDoc>,
        places: Places<'_>,
    ) -> Dispatching {
        to_dispatch(
            state,
            inbox,
            &DispatchFacts {
                parked: &BTreeSet::new(),
                ports: &PortFacts::default(),
                guarded: None,
                window: None,
                now: &at(NOW),
                places,
            },
        )
    }

    /// `item` with a `working` Worker on `host` (its row shown).
    fn working_on(item: Item, host: &HostName) -> Item {
        let mut item = with_worker(item, WorkerState::Working, None);
        item.worker.as_mut().unwrap().host = Some(host.clone());
        item
    }

    /// Review Focus 5 (final review M6, spec §10 rule 9): a one-shot call takes no place. On
    /// Desktop, with two agents at once, one agent works; an Item's rating is in flight (no
    /// Worker yet) and another's Worker is done while its review's one-shot calls run on
    /// Desktop. Neither counts: Desktop has one agent, and the next start takes its second place.
    #[test]
    fn a_one_shot_call_takes_no_place() {
        let mut reviewed = working_on(todo(5), &desktop());
        reviewed.class = Class::InReview;
        reviewed.step = Some(crate::domain::flow_step::FlowStep::Review);
        if let Some(worker) = reviewed.worker.as_mut() {
            worker.state = WorkerState::Done;
        }
        let state = batch_of(vec![
            ("acme-demo-1", working_on(todo(1), &desktop())),
            ("acme-demo-2", todo(2)),
            ("acme-demo-5", reviewed),
            ("acme-demo-6", item("acme/demo", 6, "todo")),
        ]);
        let (machines, clones) = (machines(2), clones());
        let places = Places {
            machines: &machines[..1],
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };

        assert_eq!(places.agents_on(&state, &desktop()), 1);
        let dispatching = placed(&state, &inbox(), places);
        let on: Vec<_> = dispatching
            .start
            .iter()
            .map(|start| (start.item.clone(), start.host.clone()))
            .collect();
        assert_eq!(on, vec![(item_id("acme-demo-2"), Some(desktop()))]);
    }

    /// Issue #132: three Items whose Worker is `working` in the store but whose session the
    /// engine read idle (a turn that ended or was cut at the usage limit) take no place, so
    /// the held Item starts. Desktop has three agents at once, the same rule the HUD's
    /// "agents <running> of <limit>" reads.
    #[test]
    fn working_workers_whose_sessions_are_idle_take_no_place() {
        let state = batch_of(vec![
            ("acme-demo-1", working_on(todo(1), &desktop())),
            ("acme-demo-2", working_on(todo(2), &desktop())),
            ("acme-demo-3", working_on(todo(3), &desktop())),
            ("acme-demo-4", todo(4)),
        ]);
        let (machines, clones) = (machines(3), clones());
        let busy = Places {
            machines: &machines[..1],
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        assert_eq!(busy.agents_on(&state, &desktop()), 3);
        assert_eq!(
            placed(&state, &inbox(), busy).held,
            vec![(item_id("acme-demo-4"), Held::Machine(desktop()))],
            "no session is read idle: the three agents hold the places"
        );

        let idle = [
            item_id("acme-demo-1"),
            item_id("acme-demo-2"),
            item_id("acme-demo-3"),
        ];
        let stalled = Places {
            idle: &idle,
            ..busy
        };
        assert_eq!(stalled.agents_on(&state, &desktop()), 0);
        let dispatching = placed(&state, &inbox(), stalled);
        assert_eq!(
            dispatching
                .start
                .iter()
                .map(|start| start.item.clone())
                .collect::<Vec<_>>(),
            vec![item_id("acme-demo-4")],
            "the idle sessions free their places"
        );
    }

    /// Issue #132: one idle session frees one place, not the others.
    #[test]
    fn one_idle_session_frees_one_place() {
        let state = batch_of(vec![
            ("acme-demo-1", working_on(todo(1), &desktop())),
            ("acme-demo-2", working_on(todo(2), &desktop())),
        ]);
        let (machines, clones) = (machines(2), clones());
        let idle = [item_id("acme-demo-1")];
        let places = Places {
            machines: &machines[..1],
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &idle,
        };
        assert_eq!(places.agents_on(&state, &desktop()), 1);
    }

    /// Review Focus 5: Desktop runs two agents at once, counted on the whole workspace: an
    /// agent of another batch (outside this view) and one of this batch take both places, so
    /// the next start goes to Laptop, and with Laptop full too the third waits for Desktop.
    #[test]
    fn a_machine_with_two_agents_holds_the_third() {
        let state = batch_of(vec![
            ("acme-demo-1", working_on(todo(1), &desktop())),
            ("acme-demo-2", todo(2)),
            ("acme-demo-3", todo(3)),
        ]);
        let mut whole = state.clone();
        let mut other = working_on(todo(9), &desktop());
        other.batch = Some(BatchId::new("b2").unwrap());
        whole.items.insert(item_id("acme-demo-9"), other);
        let (machines, clones) = (machines(2), clones());
        let places = Places {
            machines: &machines[..1],
            clones: &clones,
            whole: Some(&whole),
            failed: &[],
            idle: &[],
        };
        assert_eq!(
            places.agents_on(&state, &desktop()),
            2,
            "the whole workspace"
        );
        let held = placed(&state, &inbox(), places);
        assert_eq!(held.start, Vec::new());
        assert_eq!(
            held.held,
            vec![
                (item_id("acme-demo-2"), Held::Machine(desktop())),
                (item_id("acme-demo-3"), Held::Machine(desktop())),
            ]
        );

        let both = Places {
            machines: &machines,
            ..places
        };
        let dispatching = placed(&state, &inbox(), both);
        let on: Vec<_> = dispatching
            .start
            .iter()
            .map(|start| (start.item.clone(), start.host.clone()))
            .collect();
        assert_eq!(
            on,
            vec![
                (item_id("acme-demo-2"), Some(laptop())),
                (item_id("acme-demo-3"), Some(laptop())),
            ]
        );
        let one_on_laptop = Places {
            machines: &[
                machines[0].clone(),
                Machine {
                    agents_at_once: 1,
                    ..machines[1].clone()
                },
            ],
            ..places
        };
        assert_eq!(
            placed(&state, &inbox(), one_on_laptop).held,
            vec![(item_id("acme-demo-3"), Held::Machine(desktop()))],
            "the third waits for the first machine that holds its clone"
        );
    }

    /// `inbox` with acme/demo tied to `names`, in that order (a taken `repoSetup` doc, D10).
    fn tied(mut inbox: BTreeMap<InboxId, InboxDoc>, names: &[&str]) -> BTreeMap<InboxId, InboxDoc> {
        let doc: InboxDoc = serde_json::from_value(serde_json::json!({
            "kind": "repoSetup", "repo": "acme/demo",
            "rows": {"machines": {"kind": "order", "machines": names}},
            "at": "2026-11-01T09:00:00.000Z", "doneAt": "2026-11-01T09:00:01.000Z", "note": null
        }))
        .unwrap();
        inbox.insert(id("1793534400000-repoSetup-t"), doc);
        inbox
    }

    /// Where each start of `dispatching` goes.
    fn hosts_of(dispatching: &Dispatching) -> Vec<Option<HostName>> {
        dispatching
            .start
            .iter()
            .map(|start| start.host.clone())
            .collect()
    }

    /// Review Focus 4, D10: the default Tie `All` keeps today's way: the first ticked machine
    /// (in the user's order) that holds the clone and has a free place.
    #[test]
    fn all_keeps_todays_first_machine_with_the_clone() {
        let state = batch_of(vec![("acme-demo-1", todo(1))]);
        let (machines, clones) = (machines(1), clones());
        let places = Places {
            machines: &machines,
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        assert_eq!(
            hosts_of(&placed(&state, &inbox(), places)),
            vec![Some(desktop())]
        );
    }

    /// P5-R33 (A9): under `All`, an Item of a repository no machine holds waits for its clone
    /// on the first ticked machine that is up (each dispatch sends that clone again, as an
    /// `Order`'s), and starts nowhere else; a clone on a machine that is down clones nothing.
    #[test]
    fn all_with_no_clone_anywhere_waits_for_its_clone_on_the_first_ticked_up_machine() {
        let state = batch_of(vec![("acme-demo-1", todo(1))]);
        let machines = machines(1);
        let places = Places {
            machines: &machines,
            clones: &[],
            whole: None,
            failed: &[],
            idle: &[],
        };
        let waits = placed(&state, &inbox(), places);
        assert_eq!(waits.start, Vec::new());
        assert_eq!(
            waits.held,
            vec![(item_id("acme-demo-1"), Held::Cloning(desktop()))]
        );
        let clones = clones();
        let down = [
            Machine {
                up: false,
                ..machines[0].clone()
            },
            machines[1].clone(),
        ];
        let held = placed(
            &state,
            &inbox(),
            Places {
                machines: &down,
                clones: &clones[..1],
                whole: None,
                failed: &[],
                idle: &[],
            },
        );
        assert_eq!(
            held.held,
            vec![(item_id("acme-demo-1"), Held::Machine(desktop()))]
        );
    }

    /// P5-R39 (re-review 2, I1): a clone that failed on the machine the Tie picks holds the Item
    /// as "clone failed on <machine>: <reason>" (wait `cloneFailed`), on the Item and in "What
    /// holds work now", and sends no clone (Try again does); once Try again took it again the Item
    /// waits for the clone again, and a landed clone releases it as before.
    #[test]
    fn a_failed_clone_holds_the_item_with_its_reason_until_try_again() {
        let mut waiting = todo(1);
        waiting.tier = None;
        waiting.next = Some(super::WAITS_FOR_A_CLONE.to_owned());
        let mut state = batch_of(vec![("acme-demo-1", waiting)]);
        let machines = machines(1);
        let failed = [super::FailedClone {
            repo: RepoName::new("acme/demo").unwrap(),
            host: desktop(),
            reason: "Repository not found".to_owned(),
        }];
        let places = Places {
            machines: &machines,
            clones: &[],
            whole: None,
            failed: &failed,
            idle: &[],
        };

        let work = super::clone_waits(&mut state, &inbox(), &BTreeSet::new(), &places);

        assert_eq!(work, Vec::new(), "no clone until Try again");
        let line = "clone failed on Desktop: Repository not found";
        assert_eq!(
            state.items[&item_id("acme-demo-1")].next.as_deref(),
            Some(line)
        );
        let held = Held::CloneFailed(desktop(), "Repository not found".to_owned());
        assert_eq!(held.wait(&places), Some(StartWait::CloneFailed));
        let listed: Vec<(StartWait, String)> =
            super::holds_now(&state, &BTreeSet::new(), &machines)
                .into_iter()
                .map(|hold| (hold.wait, hold.reason))
                .collect();
        assert_eq!(listed, vec![(StartWait::CloneFailed, line.to_owned())]);

        // Try again: the actor's clone runs, so the failure is gone: the Item waits for it again.
        let again = super::clone_waits(
            &mut state,
            &inbox(),
            &BTreeSet::new(),
            &Places {
                failed: &[],
                idle: &[],
                ..places
            },
        );
        assert_eq!(again.len(), 1, "{again:?}");
        assert_eq!(
            state.items[&item_id("acme-demo-1")].next.as_deref(),
            Some("waits for its clone on Desktop")
        );
    }

    /// P5-R38: an Item that waits for its clone gets it while an open card parks it (the board
    /// e2e's start card): the card waits for nothing the clone changes.
    #[test]
    fn a_parked_item_that_waits_for_its_clone_still_gets_it() {
        let mut waiting = todo(1);
        waiting.tier = None;
        waiting.next = Some(super::WAITS_FOR_A_CLONE.to_owned());
        let mut state = batch_of(vec![("acme-demo-1", waiting)]);
        let machines = machines(1);
        let places = Places {
            machines: &machines,
            clones: &[],
            whole: None,
            failed: &[],
            idle: &[],
        };
        let parked = BTreeSet::from([item_id("acme-demo-1")]);

        let work = super::clone_waits(&mut state, &inbox(), &parked, &places);

        assert_eq!(
            work,
            vec![Work::CloneRepo {
                repo: RepoName::new("acme/demo").unwrap(),
                host: desktop(),
            }]
        );
        assert_eq!(
            state.items[&item_id("acme-demo-1")].next.as_deref(),
            Some("waits for its clone on Desktop")
        );
    }

    /// P5-R38: an Item rated in an earlier batch (its rating kept) that the board finds with no
    /// clone waits for it too, and gets it, before any start card's Yes.
    #[test]
    fn a_rated_item_that_waits_for_its_clone_gets_it() {
        let mut waiting = todo(1);
        waiting.next = Some(super::WAITS_FOR_A_CLONE.to_owned());
        assert!(waiting.tier.is_some());
        let mut state = batch_of(vec![("acme-demo-1", waiting)]);
        let machines = machines(1);
        let places = Places {
            machines: &machines,
            clones: &[],
            whole: None,
            failed: &[],
            idle: &[],
        };

        let work = super::clone_waits(&mut state, &inbox(), &BTreeSet::new(), &places);

        assert_eq!(work.len(), 1, "{work:?}");
    }

    /// D10: an `Order` takes the first machine in the Tie's order that is free, not the user's
    /// machine order: Laptop first, then Desktop once Laptop is full.
    #[test]
    fn an_order_takes_the_first_free_machine_in_the_ties_order() {
        let state = batch_of(vec![("acme-demo-1", todo(1)), ("acme-demo-2", todo(2))]);
        let (machines, clones) = (machines(1), clones());
        let places = Places {
            machines: &machines,
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        let order = tied(inbox(), &["Laptop", "Desktop"]);
        assert_eq!(
            hosts_of(&placed(&state, &order, places)),
            vec![Some(laptop()), Some(desktop())]
        );
    }

    /// D10: a machine out of the Tie takes no start, even with the clone and a free place:
    /// with Laptop full the next Item waits for Laptop.
    #[test]
    fn a_machine_out_of_the_tie_takes_no_start() {
        let state = batch_of(vec![("acme-demo-1", todo(1)), ("acme-demo-2", todo(2))]);
        let (machines, clones) = (machines(1), clones());
        let places = Places {
            machines: &machines,
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        let dispatching = placed(&state, &tied(inbox(), &["Laptop"]), places);
        assert_eq!(hosts_of(&dispatching), vec![Some(laptop())]);
        assert_eq!(
            dispatching.held,
            vec![(item_id("acme-demo-2"), Held::Machine(laptop()))]
        );
        // Tied to a machine that lacks the clone: it waits for the clone, never Desktop's.
        let on_desktop = &clones[..1];
        let waits = placed(
            &state,
            &tied(inbox(), &["Laptop"]),
            Places {
                clones: on_desktop,
                ..places
            },
        );
        assert_eq!(waits.start, Vec::new());
        assert_eq!(
            waits.held[0],
            (item_id("acme-demo-1"), Held::Cloning(laptop()))
        );
        assert_eq!(
            Held::Cloning(laptop()).next(),
            "waits for its clone on Laptop"
        );
    }

    /// D11: a clone that failed on one machine leaves the others working: tied to Laptop then
    /// Desktop, with Laptop's clone missing (it failed), the Item starts on Desktop.
    #[test]
    fn a_failed_clone_on_one_machine_leaves_the_others_working() {
        let state = batch_of(vec![("acme-demo-1", todo(1))]);
        let (machines, clones) = (machines(1), clones());
        let places = Places {
            machines: &machines,
            clones: &clones[..1],
            whole: None,
            failed: &[],
            idle: &[],
        };
        let order = tied(inbox(), &["Laptop", "Desktop"]);
        assert_eq!(
            hosts_of(&placed(&state, &order, places)),
            vec![Some(desktop())]
        );
    }

    /// P5-R5: an `Order` whose machines are all gone, unticked or down holds its Items with
    /// "no machine of this repository is up", and never falls back to `All`.
    #[test]
    fn an_order_of_gone_machines_holds_the_items_and_never_means_all() {
        let state = batch_of(vec![("acme-demo-1", todo(1))]);
        let (machines, clones) = (machines(1), clones());
        let places = Places {
            machines: &machines,
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        let gone = placed(&state, &tied(inbox(), &["Ubuntu"]), places);
        assert_eq!(gone.start, Vec::new());
        assert_eq!(
            gone.held,
            vec![(item_id("acme-demo-1"), Held::NoTiedMachine)]
        );
        assert_eq!(
            Held::NoTiedMachine.next(),
            "no machine of this repository is up"
        );
        let down = [
            machines[0].clone(),
            Machine {
                up: false,
                ..machines[1].clone()
            },
        ];
        let held = placed(
            &state,
            &tied(inbox(), &["Laptop"]),
            Places {
                machines: &down,
                ..places
            },
        );
        assert_eq!(
            held.held,
            vec![(item_id("acme-demo-1"), Held::NoTiedMachine)]
        );
    }

    /// Re-review 2 M1: an Item whose tied machines are all down while its clone exists is no
    /// Item that waits for its clone (not left unrated, not read again at each scan); one no
    /// machine holds the clone of, with no machine up, is, on its own line.
    #[test]
    fn only_an_item_with_no_clone_anywhere_waits_for_its_clone() {
        let mut down = todo(1);
        down.tier = None;
        down.next = Some(Held::NoTiedMachine.next());
        assert!(!super::waits_for_a_clone(&down));
        down.next = Some(Held::NoMachineToClone.next());
        assert!(super::waits_for_a_clone(&down));
        assert_eq!(
            Held::NoMachineToClone.next(),
            "waits for its clone: no machine of this repository is up"
        );
    }

    /// Final review I2, D10: the Tie's two holds have their reason on the wire, so a cell says
    /// HELD and "What holds work now" lists them: no machine of the repository up reads as a
    /// machine that is down (`machineDown`), a clone being made as `cloning`, each with its line.
    #[test]
    fn the_ties_two_holds_have_their_wait_and_are_listed() {
        let (machines, clones) = (machines(1), clones());
        let places = Places {
            machines: &machines,
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        assert_eq!(
            Held::NoTiedMachine.wait(&places),
            Some(StartWait::MachineDown)
        );
        assert_eq!(
            Held::Cloning(laptop()).wait(&places),
            Some(StartWait::Cloning)
        );
        let line = |n: u32, held: Held| {
            let mut item = todo(n);
            item.next = Some(held.next());
            item
        };
        let state = batch_of(vec![
            ("acme-demo-1", line(1, Held::NoTiedMachine)),
            ("acme-demo-2", line(2, Held::Cloning(laptop()))),
        ]);
        let listed: Vec<(String, StartWait, String)> =
            super::holds_now(&state, &BTreeSet::new(), &machines)
                .into_iter()
                .map(|hold| (hold.item.as_str().to_owned(), hold.wait, hold.reason))
                .collect();
        assert_eq!(
            listed,
            vec![
                (
                    "acme-demo-1".to_owned(),
                    StartWait::MachineDown,
                    "no machine of this repository is up".to_owned()
                ),
                (
                    "acme-demo-2".to_owned(),
                    StartWait::Cloning,
                    "waits for its clone on Laptop".to_owned()
                ),
            ]
        );
    }

    /// Review I2: an Item held for its clone sends the clone with each dispatch (the actor
    /// starts it once: a second while one runs is the same clone), so a restart, or a machine
    /// that was down or unticked when the doc came, never leaves it waiting for ever.
    #[test]
    fn an_item_waiting_for_its_clone_sends_the_clone() {
        let mut waiting = todo(1);
        waiting.next = Some(Held::Cloning(laptop()).next());
        let mut other = todo(2);
        other.next = Some(Held::Cloning(laptop()).next());
        let state = batch_of(vec![("acme-demo-1", waiting), ("acme-demo-2", other)]);
        assert_eq!(
            super::clone_writes(&state),
            vec![Work::CloneRepo {
                repo: RepoName::new("acme/demo").unwrap(),
                host: laptop(),
            }]
        );
        assert_eq!(
            super::clone_writes(&batch_of(vec![("acme-demo-1", todo(1))])),
            Vec::new()
        );
    }

    /// Review I3: under an `Order` the first start's trust write goes to the Tie's machine,
    /// never to the first machine in host order that holds a clone; under `All` it names none
    /// (the first ticked machine with the clone, as before).
    #[test]
    fn an_order_writes_the_first_start_trust_on_the_tied_machine_only() {
        let before = batch_of(vec![("acme-demo-1", todo(1))]);
        let mut writing = todo(1);
        writing.next = Some(super::WRITES_THE_TRUST.to_owned());
        let mut next = batch_of(vec![("acme-demo-1", writing)]);
        next.workspace.trusting.insert("acme/demo".to_owned());
        let (machines, clones) = (machines(1), clones());
        let places = Places {
            machines: &machines,
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        let repo = RepoName::new("acme/demo").unwrap();
        assert_eq!(
            super::trust_writes(&before, &next, &tied(inbox(), &["Laptop"]), &places),
            vec![Work::Trust {
                repo: repo.clone(),
                host: Some(laptop())
            }]
        );
        assert_eq!(
            super::trust_writes(&before, &next, &inbox(), &places),
            vec![Work::Trust {
                repo: repo.clone(),
                host: Some(desktop())
            }],
            "All: the machine the start lands on, the first with the clone"
        );
        // P5-C14: the trust is written where the start lands. Tied to Laptop then Desktop,
        // with Laptop's one place taken, the start goes to Desktop, and so does the trust.
        let mut busy = next.clone();
        busy.items
            .insert(item_id("acme-demo-9"), working_on(todo(9), &laptop()));
        let mut busy_before = before.clone();
        busy_before
            .items
            .insert(item_id("acme-demo-9"), working_on(todo(9), &laptop()));
        assert_eq!(
            super::trust_writes(
                &busy_before,
                &busy,
                &tied(inbox(), &["Laptop", "Desktop"]),
                &places
            ),
            vec![Work::Trust {
                repo,
                host: Some(desktop())
            }]
        );
    }

    /// D4: a machine whose "agents may run here" is off (the local machine, the only one that
    /// stays listed unticked) takes no start, even with its clone and free places: the Item
    /// waits with the machine's name, no start goes out (so no trust write follows it), and
    /// once the machine is ticked the same Item starts there.
    #[test]
    fn an_unticked_local_machine_takes_no_start() {
        let state = batch_of(vec![("acme-demo-1", todo(1))]);
        let clones = clones();
        let unticked = vec![Machine {
            ticked: false,
            ..machines(2)[0].clone()
        }];
        let places = Places {
            machines: &unticked,
            clones: &clones[..1],
            whole: None,
            failed: &[],
            idle: &[],
        };
        let dispatching = placed(&state, &inbox(), places);
        assert_eq!(dispatching.start, Vec::new());
        assert_eq!(
            dispatching.held,
            vec![(item_id("acme-demo-1"), Held::Unticked(desktop()))]
        );
        assert_eq!(
            Held::Unticked(desktop()).next(),
            "waits: agents may not run on Desktop"
        );
        assert_eq!(
            Held::Unticked(desktop()).wait(&places),
            Some(StartWait::Unticked)
        );
        // Another ticked machine with the clone takes it; its own machine (a Worker that ran
        // there) unticked holds it, and it never moves to another.
        let (two, both) = (machines(2), clones.clone());
        let desktop_off = [
            Machine {
                ticked: false,
                ..two[0].clone()
            },
            two[1].clone(),
        ];
        let places = Places {
            machines: &desktop_off,
            clones: &both,
            whole: None,
            failed: &[],
            idle: &[],
        };
        let on: Vec<_> = placed(&state, &inbox(), places)
            .start
            .into_iter()
            .map(|start| start.host)
            .collect();
        assert_eq!(
            on,
            vec![Some(laptop())],
            "the next ticked machine with the clone"
        );
        let mut own = todo(2);
        own.start_on = Some(crate::domain::item::StartChoice {
            host: Some(desktop()),
            ..crate::domain::item::StartChoice::default()
        });
        let owned = batch_of(vec![("acme-demo-2", own)]);
        assert_eq!(
            placed(&owned, &inbox(), places).held,
            vec![(item_id("acme-demo-2"), Held::Unticked(desktop()))]
        );
        let ticked = [two[0].clone()];
        let places = Places {
            machines: &ticked,
            clones: &clones[..1],
            whole: None,
            failed: &[],
            idle: &[],
        };
        assert_eq!(placed(&state, &inbox(), places).start.len(), 1);
    }

    /// P5-C7 (Review Focus 2): while two ticked machines' GitHub logins disagree, no start goes
    /// out on any machine, the one on the workspace's first account too: every Item waits with
    /// the one line that names both logins (`otherAccount`). One account again lifts the hold.
    #[test]
    fn a_login_that_changes_after_the_tick_holds_its_starts() {
        let state = batch_of(vec![("acme-demo-1", todo(1)), ("acme-demo-2", todo(2))]);
        let (two, clones) = (machines(2), clones());
        let other = AccountFit::Other {
            login: "reviewer-b".to_owned(),
            workspace: "reviewer-a".to_owned(),
        };
        let disagree = [
            two[0].clone(),
            Machine {
                account: other,
                ..two[1].clone()
            },
        ];
        let places = Places {
            machines: &disagree,
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        let line = "Machines are signed in to GitHub as @reviewer-a and @reviewer-b: sign them in to one account";
        let held = Held::Accounts(line.to_owned());
        let dispatching = placed(&state, &inbox(), places);
        assert_eq!(dispatching.start, Vec::new());
        assert_eq!(
            dispatching.held,
            vec![
                (item_id("acme-demo-1"), held.clone()),
                (item_id("acme-demo-2"), held.clone())
            ]
        );
        assert_eq!(held.clone().next(), line);
        assert_eq!(held.wait(&places), Some(StartWait::OtherAccount));
        assert!(Held::for_room(line));
        let lines = holds_now(
            &with_next(&state, "acme-demo-1", line),
            &BTreeSet::new(),
            &disagree,
        );
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].wait, StartWait::OtherAccount);
        // A start outside the dispatch (a restart, an escalation) waits too.
        assert_eq!(
            super::restart_place(
                &state,
                &BTreeMap::new(),
                &places,
                &state.items[&item_id("acme-demo-1")]
            ),
            Some(Held::Accounts(line.to_owned()))
        );

        let one = [two[0].clone(), two[1].clone()];
        let places = Places {
            machines: &one,
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        assert_eq!(placed(&state, &inbox(), places).start.len(), 2);
    }

    /// `state` with Item `id`'s `next` set to `line`.
    fn with_next(state: &HudState, id: &str, line: &str) -> HudState {
        let mut state = state.clone();
        state.items.get_mut(&item_id(id)).unwrap().next = Some(line.to_owned());
        state
    }

    /// Issue #35: the machine's agents at once is the only limit. Desktop has places for two,
    /// and a batch starts two of its Items there, whatever an older store said of its own limit;
    /// a third waits for Desktop, never for its batch.
    #[test]
    fn a_start_waits_only_for_its_machine() {
        let state = batch_of(vec![
            ("acme-demo-1", todo(1)),
            ("acme-demo-2", todo(2)),
            ("acme-demo-3", todo(3)),
        ]);
        let (machines, clones) = (machines(2), clones());
        let places = Places {
            machines: &machines[..1],
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        let dispatching = placed(&state, &inbox(), places);
        assert_eq!(
            dispatching
                .start
                .iter()
                .map(|start| (start.item.clone(), start.host.clone()))
                .collect::<Vec<_>>(),
            vec![
                (item_id("acme-demo-1"), Some(desktop())),
                (item_id("acme-demo-2"), Some(desktop())),
            ]
        );
        assert_eq!(
            dispatching.held,
            vec![(item_id("acme-demo-3"), Held::Machine(desktop()))]
        );
    }

    /// §10 rule 9: a session counts (a Research session, as a Worker), a one-shot call does not (an
    /// Item whose rating runs has no Worker). Desktop runs two: the Agent takes one, the
    /// rating none, so one start goes and the next waits.
    #[test]
    fn an_agent_counts_and_a_rating_does_not() {
        let mut cause = on_research(1);
        cause.worker = Some(Worker::agent(Role::Cause));
        cause.worker.as_mut().unwrap().host = Some(desktop());
        let mut rating = item("acme/demo", 4, "todo");
        rating.next = Some("rating".to_owned());
        let state = batch_of(vec![
            ("acme-demo-1", cause),
            ("acme-demo-4", rating),
            ("acme-demo-2", todo(2)),
            ("acme-demo-3", todo(3)),
        ]);
        let (machines, clones) = (machines(2), clones());
        let places = Places {
            machines: &machines[..1],
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        assert_eq!(places.agents_on(&state, &desktop()), 1);
        let dispatching = placed(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox()),
            places,
        );
        assert_eq!(
            dispatching
                .start
                .iter()
                .map(|start| start.item.clone())
                .collect::<Vec<_>>(),
            vec![item_id("acme-demo-2")]
        );
        assert_eq!(
            dispatching.held,
            vec![(item_id("acme-demo-3"), Held::Machine(desktop()))]
        );
    }

    /// D7, D14: the Worker names its machine when its start is sent: the first free one, or the
    /// one its start card's row chose; a restart keeps it.
    #[test]
    fn the_worker_names_its_host_at_dispatch() {
        let mut chosen = todo(2);
        chosen.start_on = Some(crate::domain::item::StartChoice {
            tier: None,
            host: Some(laptop()),
        });
        let state = batch_of(vec![("acme-demo-1", todo(1)), ("acme-demo-2", chosen)]);
        let (machines, clones) = (machines(2), clones());
        let (next, work) = super::dispatch_again(
            &state,
            &inbox(),
            &DispatchFacts {
                parked: &BTreeSet::new(),
                ports: &PortFacts::default(),
                guarded: None,
                window: None,
                now: &at(NOW),
                places: Places {
                    machines: &machines,
                    clones: &clones,
                    whole: None,
                    failed: &[],
                    idle: &[],
                },
            },
        )
        .unwrap();
        assert_eq!(
            work.iter()
                .filter(|work| matches!(work, Work::Dispatch { .. }))
                .count(),
            2,
            "{work:?}"
        );
        let host = |id: &str| {
            next.items[&item_id(id)]
                .worker
                .as_ref()
                .unwrap()
                .host
                .clone()
        };
        assert_eq!(host("acme-demo-1"), Some(desktop()));
        assert_eq!(host("acme-demo-2"), Some(laptop()), "the row's choice");
        assert_eq!(
            next.items[&item_id("acme-demo-2")].machine(),
            Some(&laptop())
        );
        assert!(
            next.items[&item_id("acme-demo-1")]
                .worker
                .as_ref()
                .unwrap()
                .start_in_flight()
        );
    }

    /// Review Focus 5: a machine that goes down frees no place until its agents are known gone;
    /// a free start prefers a machine that is up, and the start card's "starts now" says no for
    /// a row whose machine is down, and for every row while the workspace is paused.
    #[test]
    fn a_down_machine_frees_no_place_and_a_start_prefers_one_that_is_up() {
        let state = batch_of(vec![
            ("acme-demo-1", working_on(todo(1), &desktop())),
            ("acme-demo-2", todo(2)),
        ]);
        let mut machines = machines(1);
        machines[0].up = false;
        let clones = clones();
        let places = Places {
            machines: &machines,
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        assert_eq!(places.agents_on(&state, &desktop()), 1, "still counted");
        let dispatching = placed(&state, &inbox(), places);
        assert_eq!(dispatching.start[0].host, Some(laptop()));

        let mut two = machines.clone();
        two[0].agents_at_once = 2;
        let down_first = Places {
            machines: &two,
            ..places
        };
        assert_eq!(
            placed(&state, &inbox(), down_first).start[0].host,
            Some(laptop()),
            "an up machine before a down one with a free place"
        );
        let only_desktop = Places {
            machines: &two[..1],
            ..places
        };
        // Spec §5.3: only a machine that is up takes a start; with none, the start is held.
        assert_eq!(
            placed(&state, &inbox(), only_desktop).held,
            vec![(item_id("acme-demo-2"), Held::Machine(desktop()))],
            "never sent to a machine that is down"
        );
        let (parked, ports, now) = (BTreeSet::new(), PortFacts::default(), at(NOW));
        let facts = |places| DispatchFacts {
            parked: &parked,
            ports: &ports,
            guarded: None,
            window: None,
            now: &now,
            places,
        };
        let rows = [item_id("acme-demo-2")];
        assert_eq!(
            super::starts_now(&state, &inbox(), &rows, &facts(only_desktop)),
            BTreeMap::from([(item_id("acme-demo-2"), Err(StartWait::MachineDown.into()))]),
            "its machine is down (Ruling R34)"
        );
        assert_eq!(
            super::starts_now(&state, &inbox(), &rows, &facts(places)),
            BTreeMap::from([(item_id("acme-demo-2"), Ok(Some(laptop())))])
        );
        let mut paused = state.clone();
        paused.workspace.paused = Some(crate::domain::workspace::Paused {
            at: at(NOW),
            held: Vec::new(),
            before: BTreeMap::new(),
        });
        assert_eq!(
            super::starts_now(&paused, &inbox(), &rows, &facts(places)),
            BTreeMap::from([(item_id("acme-demo-2"), Err(StartWait::Paused.into()))]),
            "nothing starts while paused"
        );
    }

    /// Review I1 of Task 7a: Desktop is up and full, Laptop is asleep with free places: the start
    /// waits (never sent to the sleeping machine); once Desktop frees a place it starts there.
    #[test]
    fn a_start_waits_for_an_up_machine_with_a_free_place() {
        let mut state = batch_of(vec![
            ("acme-demo-1", working_on(todo(1), &desktop())),
            ("acme-demo-2", todo(2)),
        ]);
        let mut machines = machines(1);
        machines[1].up = false;
        let clones = clones();
        let places = Places {
            machines: &machines,
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        let held = placed(&state, &inbox(), places);
        assert_eq!(held.start, Vec::new());
        assert_eq!(
            held.held,
            vec![(item_id("acme-demo-2"), Held::Machine(desktop()))]
        );

        // Its agent opened its PR: Desktop's place is free.
        let first = state.items.get_mut(&item_id("acme-demo-1")).unwrap();
        first.class = Class::InReview;
        first.worker.as_mut().unwrap().state = WorkerState::Done;
        let freed = placed(&state, &inbox(), places);
        assert_eq!(
            freed
                .start
                .iter()
                .map(|start| (start.item.clone(), start.host.clone()))
                .collect::<Vec<_>>(),
            vec![(item_id("acme-demo-2"), Some(desktop()))]
        );
    }

    /// Review M4 of Task 7a: with no batch in the workspace (only loose work), a restart (a
    /// retry, an escalation, a branch start) still needs a free place on its machine.
    #[test]
    fn a_loose_restart_with_no_batch_waits_for_its_machine() {
        let mut ended = with_worker(todo(2), WorkerState::Failed, None);
        ended.worker.as_mut().unwrap().host = Some(desktop());
        let state = state(
            vec![
                ("acme-demo-1", working_on(todo(1), &desktop())),
                ("acme-demo-2", ended),
            ],
            vec![],
        );
        assert!(state.workspace.batches.is_empty());
        let (machines, clones) = (machines(1), clones());
        let places = Places {
            machines: &machines,
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        let room = |places: &Places<'_>| {
            crate::domain::commands::restart_room(
                &state,
                &BTreeMap::new(),
                &item_id("acme-demo-2"),
                false,
                places,
            )
        };
        assert_eq!(room(&places), Some(Held::Machine(desktop())));
        assert_eq!(room(&Places::NONE), None, "no machine known: no limit");
    }

    /// Ruling R43, board 5.16: "What holds work now" lists each held Item with the engine's line
    /// and the board's reason: a full machine (`agent`), one that is down (`machineDown`, "<name>
    /// is down"), an old store's batch line (issue #35: an agent place), the usage rules (the
    /// hold rule and the Usage card), the Setup and the pause. A parked Item, an Item whose Worker is live and one held
    /// for something the board has no word for (a port) are not listed.
    #[test]
    fn holds_now_lists_each_held_item_with_its_reason() {
        let line = |n: u32, next: &str| {
            let mut item = todo(n);
            item.next = Some(next.to_owned());
            item
        };
        let on_desktop = Held::Machine(desktop()).next();
        let usage = Held::Usage(95).next();
        let state = batch_of(vec![
            ("acme-demo-1", line(1, &on_desktop)),
            ("acme-demo-2", line(2, &Held::Machine(laptop()).next())),
            (
                "acme-demo-3",
                line(3, "waits: My iteration in acme/6 runs 3 agents at once"),
            ),
            ("acme-demo-4", line(4, &usage)),
            ("acme-demo-5", line(5, WAITS_FOR_THE_WINDOW_CARD)),
            ("acme-demo-6", line(6, WAITS_FOR_THE_SETUP)),
            ("acme-demo-7", line(7, "paused: sends the fix round")),
            ("acme-demo-8", line(8, super::WAITS_FOR_PORT)),
            ("acme-demo-9", line(9, &usage)),
            (
                "acme-demo-10",
                working_on(line(10, &on_desktop), &desktop()),
            ),
        ]);
        let mut machines = machines(1);
        machines[1].up = false;
        let parked = BTreeSet::from([item_id("acme-demo-9")]);

        let holds = super::holds_now(&state, &parked, &machines);

        let listed: Vec<(&str, StartWait, &str)> = holds
            .iter()
            .map(|hold| (hold.item.as_str(), hold.wait, hold.reason.as_str()))
            .collect();
        assert_eq!(
            listed,
            vec![
                (
                    "acme-demo-1",
                    StartWait::Agent,
                    "waits for a free agent place on Desktop"
                ),
                ("acme-demo-2", StartWait::MachineDown, "Laptop is down"),
                (
                    "acme-demo-3",
                    StartWait::Agent,
                    "waits: My iteration in acme/6 runs 3 agents at once"
                ),
                (
                    "acme-demo-4",
                    StartWait::Usage,
                    "usage above 95 %: starts wait"
                ),
                (
                    "acme-demo-5",
                    StartWait::Usage,
                    "waits for your answer on the usage window"
                ),
                (
                    "acme-demo-6",
                    StartWait::Setup,
                    "waits for the repository's setup"
                ),
                (
                    "acme-demo-7",
                    StartWait::Paused,
                    "paused: sends the fix round"
                ),
            ]
        );
    }

    /// Issue #30: an In Review Item whose open work is another person's waits on them: "What
    /// holds work now" lists it with its why and what ends it, and the HUD shows it held.
    #[test]
    fn an_item_whose_work_is_another_persons_is_held_on_them() {
        let mut waiting = crate::domain::carry::examples::item("acme/demo", 12, "blocked");
        waiting.next = Some(
            "waits on @reviewer-a: In Review, and its open work is theirs · waits for a PR \
             that closes #12, a close of #12, or a move to In Progress · assigned to \
             reviewer-a · updated 2026-10-28"
                .to_owned(),
        );
        let held = super::held_now(&waiting);
        let state = crate::domain::carry::examples::state(vec![("acme-demo-12", waiting)], vec![]);

        let holds = super::holds_now(&state, &BTreeSet::new(), &[]);

        assert!(held);
        assert_eq!(
            holds
                .iter()
                .map(|hold| (hold.wait, hold.reason.as_str()))
                .collect::<Vec<_>>(),
            [(
                StartWait::Person,
                "waits on @reviewer-a: In Review, and its open work is theirs · waits for a PR \
                 that closes #12, a close of #12, or a move to In Progress"
            )]
        );
    }

    /// Issue #30: a block the board made on a foreign blocker is no hold: it stays blocked
    /// until the blocker closes.
    #[test]
    fn a_foreign_blocker_is_no_hold() {
        let mut blocked = crate::domain::carry::examples::item("acme/demo", 15, "blocked");
        blocked.next = Some(
            "blocked by acme/demo#31 (reviewer-a) · waits for acme/demo#31 to close".to_owned(),
        );

        assert!(!super::held_now(&blocked));
    }

    /// Desktop, its free disk under the floor (bounded resources).
    fn disk_low() -> Low {
        Low::Disk {
            folder: std::path::PathBuf::from("/home/user/Repositories"),
            free: 9_000_000_000,
        }
    }

    /// Bounded resources: a start card's row on a machine whose disk is under the floor waits
    /// with `disk`, and the Item's line names the machine ("waits for free disk on Desktop").
    #[test]
    fn a_start_waits_for_disk_under_the_floor() {
        let state = batch_of(vec![("acme-demo-2", todo(2))]);
        let (mut machines, clones) = (machines(2), clones());
        machines[0].low = Some(disk_low());
        let places = Places {
            machines: &machines[..1],
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        let held = placed(&state, &inbox(), places);
        assert_eq!(held.start, Vec::new());
        assert_eq!(
            held.held,
            vec![(item_id("acme-demo-2"), Held::Room(desktop(), disk_low()))]
        );
        let next = Held::Room(desktop(), disk_low()).next();
        assert!(next.starts_with("waits for free disk on "), "{next}");
        assert_eq!(next, "waits for free disk on Desktop");
        assert!(Held::for_room(&next) && is_held_line(&next));

        let (parked, ports, now) = (BTreeSet::new(), PortFacts::default(), at(NOW));
        let facts = DispatchFacts {
            parked: &parked,
            ports: &ports,
            guarded: None,
            window: None,
            now: &now,
            places,
        };
        let rows = [item_id("acme-demo-2")];
        assert_eq!(
            super::starts_now(&state, &inbox(), &rows, &facts),
            BTreeMap::from([(item_id("acme-demo-2"), Err(StartWait::Disk.into()))])
        );

        // A machine with room beside it takes the start.
        let both = Places {
            machines: &machines,
            ..places
        };
        assert_eq!(
            placed(&state, &inbox(), both)
                .start
                .iter()
                .map(|start| start.host.clone())
                .collect::<Vec<_>>(),
            vec![Some(laptop())]
        );
    }

    /// Bounded resources: low memory holds a start as low disk does, in its own words.
    #[test]
    fn a_start_waits_for_memory_under_the_floor() {
        let state = batch_of(vec![("acme-demo-2", todo(2))]);
        let (mut machines, clones) = (machines(2), clones());
        let low = Low::Memory {
            available: 1_000_000_000,
        };
        machines[0].low = Some(low.clone());
        let places = Places {
            machines: &machines[..1],
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        let held = Held::Room(desktop(), low);
        assert_eq!(
            placed(&state, &inbox(), places).held,
            vec![(item_id("acme-demo-2"), held.clone())]
        );
        assert_eq!(held.wait(&places), Some(StartWait::Memory));
        assert_eq!(held.next(), "waits for free memory on Desktop");
    }

    /// A full machine holds its start for its place, not for its room: a free place is what it
    /// waits for first.
    #[test]
    fn a_full_machine_under_the_floor_waits_for_a_place() {
        let state = batch_of(vec![
            ("acme-demo-1", working_on(todo(1), &desktop())),
            ("acme-demo-2", todo(2)),
        ]);
        let (mut machines, clones) = (machines(1), clones());
        machines[0].low = Some(disk_low());
        let places = Places {
            machines: &machines[..1],
            clones: &clones,
            whole: None,
            failed: &[],
            idle: &[],
        };
        assert_eq!(
            placed(&state, &inbox(), places).held,
            vec![(item_id("acme-demo-2"), Held::Machine(desktop()))]
        );
    }

    /// Bounded resources: a floor only holds new work. A Worker that runs on a machine whose
    /// disk is under the floor is never stopped.
    #[test]
    fn a_running_worker_is_not_stopped_under_the_floor() {
        let state = batch_of(vec![
            ("acme-demo-1", working_on(todo(1), &desktop())),
            ("acme-demo-2", todo(2)),
        ]);
        let (mut machines, clones) = (machines(2), clones());
        machines[0].low = Some(disk_low());
        let (parked, ports, now) = (BTreeSet::new(), PortFacts::default(), at(NOW));
        let facts = DispatchFacts {
            parked: &parked,
            ports: &ports,
            guarded: None,
            window: None,
            now: &now,
            places: Places {
                machines: &machines[..1],
                clones: &clones,
                whole: None,
                failed: &[],
                idle: &[],
            },
        };
        let (next, work) = dispatch_again(&state, &inbox(), &facts).unwrap();
        assert!(
            !work.iter().any(|work| matches!(work, Work::Stop { .. })),
            "{work:?}"
        );
        assert!(
            !work
                .iter()
                .any(|work| matches!(work, Work::Dispatch { .. }))
        );
        let running = &next.items[&item_id("acme-demo-1")];
        assert_eq!(running.worker.as_ref().unwrap().state, WorkerState::Working);
        assert_eq!(
            next.items[&item_id("acme-demo-2")].next.as_deref(),
            Some("waits for free disk on Desktop")
        );
    }

    /// Review Focus 4: the disk fills while a Worker builds, then frees. The Worker goes on;
    /// the new start waits with DISK; once the disk frees, the next dispatch starts the held
    /// Item with no action of the user.
    #[test]
    fn a_held_item_starts_when_the_disk_frees() {
        let state = batch_of(vec![
            ("acme-demo-1", working_on(todo(1), &desktop())),
            ("acme-demo-2", todo(2)),
        ]);
        let (mut machines, clones) = (machines(2), clones());
        machines[0].low = Some(disk_low());
        let (parked, ports, now) = (BTreeSet::new(), PortFacts::default(), at(NOW));
        let facts = |machines| DispatchFacts {
            parked: &parked,
            ports: &ports,
            guarded: None,
            window: None,
            now: &now,
            places: Places {
                machines,
                clones: &clones,
                whole: None,
                failed: &[],
                idle: &[],
            },
        };
        let (held, _) = dispatch_again(&state, &inbox(), &facts(&machines[..1])).unwrap();
        let line = held.items[&item_id("acme-demo-2")].next.clone().unwrap();
        assert_eq!(line, "waits for free disk on Desktop");
        let holds = super::holds_now(&held, &BTreeSet::new(), &machines[..1]);
        assert_eq!(
            holds
                .iter()
                .map(|hold| (hold.item.as_str(), hold.wait, hold.reason.as_str()))
                .collect::<Vec<_>>(),
            vec![("acme-demo-2", StartWait::Disk, line.as_str())]
        );
        assert_eq!(super::room_holds(&held), BTreeSet::from([desktop()]));

        let freed = [Machine {
            low: None,
            ..machines[0].clone()
        }];
        let (started, work) = dispatch_again(&held, &inbox(), &facts(&freed)).unwrap();
        assert!(work.iter().any(|work| matches!(
            work,
            Work::Dispatch { item, .. } if *item == item_id("acme-demo-2")
        )));
        assert_eq!(
            started.items[&item_id("acme-demo-2")]
                .worker
                .as_ref()
                .map(|worker| worker.state),
            Some(WorkerState::Working)
        );
        assert_eq!(super::room_holds(&started), BTreeSet::new());
        // The start the dispatch hands out is one the state wants (final review I8).
        let wanted = super::starts_wanted(&started);
        assert_eq!(wanted, BTreeSet::from([item_id("acme-demo-2")]));

        // A Stop's take-back, a skip and a landed start each take it out.
        let mut taken_back = started.clone();
        crate::domain::rules::take_back_start(
            taken_back.items.get_mut(&item_id("acme-demo-2")).unwrap(),
        );
        assert_eq!(super::starts_wanted(&taken_back), BTreeSet::new());
        let mut skipped = started.clone();
        skipped
            .items
            .get_mut(&item_id("acme-demo-2"))
            .unwrap()
            .class = Class::Skipped;
        assert_eq!(super::starts_wanted(&skipped), BTreeSet::new());
        let mut landed = started;
        landed
            .items
            .get_mut(&item_id("acme-demo-2"))
            .unwrap()
            .worker
            .as_mut()
            .unwrap()
            .id = Some("j1".to_owned());
        assert_eq!(super::starts_wanted(&landed), BTreeSet::new());
    }

    /// The HUD's HELD · DISK FULL and LOW MEMORY rows show the engine's lines, from the shared
    /// `fixtures/hud-lines.json` (beside `the_place_lines_are_the_huds`).
    #[test]
    fn the_disk_and_memory_lines_are_the_huds() {
        let lines: Value =
            serde_json::from_str(include_str!("../../../fixtures/hud-lines.json")).unwrap();
        assert_eq!(lines["waitsForDisk"], WAITS_FOR_DISK_ON);
        assert_eq!(lines["waitsForMemory"], WAITS_FOR_MEMORY_ON);
        assert_eq!(lines["waitsForDisk"], "waits for free disk on ");
        assert_eq!(lines["waitsForMemory"], "waits for free memory on ");
    }

    /// Bounded resources: the HUD's HELD · BUILD PLACE and MODEL PLACE rows show the engine's
    /// lines, from the shared `fixtures/hud-lines.json`, and a live wait for a place names the
    /// Item's machine ("What holds work now", the maintainer's decision (a)).
    #[test]
    fn the_build_and_model_place_lines_are_the_huds() {
        let lines: Value =
            serde_json::from_str(include_str!("../../../fixtures/hud-lines.json")).unwrap();
        assert_eq!(lines["waitsForABuildPlaceOn"], WAITS_FOR_A_BUILD_PLACE_ON);
        assert_eq!(lines["waitsForAModelPlaceOn"], WAITS_FOR_A_MODEL_PLACE_ON);
        assert_eq!(
            lines["waitsForABuildPlaceOn"],
            "waits for a build place on "
        );
        assert_eq!(
            lines["waitsForAModelPlaceOn"],
            "waits for a model place on "
        );
        let mut item = todo(7);
        item.start_on = Some(crate::domain::item::StartChoice {
            host: Some(HostName::new("build-box").unwrap()),
            ..crate::domain::item::StartChoice::default()
        });
        assert_eq!(
            super::live_hold(&item, StartWait::BuildPlace).as_deref(),
            Some("waits for a build place on build-box")
        );
        assert_eq!(
            super::live_hold(&item, StartWait::CallPlace).as_deref(),
            Some("waits for a model place on build-box")
        );
        item.start_on = None;
        assert_eq!(
            super::live_hold(&item, StartWait::CallPlace).as_deref(),
            Some("waits for a model place")
        );
    }
}
