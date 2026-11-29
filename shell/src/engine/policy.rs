//! When an exited engine is started again (design section 4, Engine supervision).

use std::time::{Duration, Instant};

/// One engine child's life.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunRecord {
    /// When it was spawned.
    pub started: Instant,
    /// When it exited.
    pub exited: Instant,
    /// Its exit code; `None` when a signal ended it.
    pub code: Option<i32>,
}

/// What to do after an engine exit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Start it again after this long.
    RestartAfter(Duration),
    /// Leave it stopped.
    Stop(StopReason),
}

/// Why the engine stays stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason {
    /// Exit 3: the engine speaks another protocol.
    OutOfDate,
    /// Exit 4: the store is unreadable.
    Unreadable,
    /// A fourth exit before a 60 s run reset the count.
    TooManyExits,
    /// The program could not be started; the OS error.
    SpawnFailed(String),
}

/// The waits before the first, second and third restart of a count.
const DELAYS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(15),
];

/// A run at least this long resets the count.
const RESET_AFTER: Duration = Duration::from_secs(60);

/// Exit code of a protocol mismatch.
const EXIT_PROTOCOL: i32 = 3;

/// Exit code of an unreadable store.
const EXIT_UNREADABLE: i32 = 4;

/// The decision after the last exit in `history`, at `now`.
///
/// Exit 3 and exit 4 are never restarted. Otherwise the exits count back to the last run
/// of 60 s or more, which starts a new count: the first exit of a count waits 1 s, the
/// second 5 s, the third 15 s, and a fourth stops. The wait is measured from the exit, so
/// the time already spent since then (`now`) is taken off it.
#[must_use]
pub fn restart_decision(history: &[RunRecord], now: Instant) -> Decision {
    let Some(last) = history.last() else {
        return Decision::RestartAfter(Duration::ZERO);
    };
    match last.code {
        Some(EXIT_PROTOCOL) => return Decision::Stop(StopReason::OutOfDate),
        Some(EXIT_UNREADABLE) => return Decision::Stop(StopReason::Unreadable),
        _ => {}
    }
    let long_run = history
        .iter()
        .rposition(|record| record.exited.saturating_duration_since(record.started) >= RESET_AFTER);
    let count = history.len() - long_run.unwrap_or(0);
    match DELAYS.get(count - 1) {
        Some(delay) => {
            Decision::RestartAfter(delay.saturating_sub(now.saturating_duration_since(last.exited)))
        }
        None => Decision::Stop(StopReason::TooManyExits),
    }
}
