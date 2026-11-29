//! The clock the store reads, injected so tests and fixtures pin it.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::domain::Timestamp;

/// A source of the current instant.
pub trait Clock: Send + Sync {
    /// The current instant, in UTC.
    fn now(&self) -> Timestamp;
}

/// The wall clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

/// A clock stopped at one instant: a fixture's `now`.
#[derive(Debug, Clone)]
pub struct FixedClock(pub Timestamp);

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| {
                i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
            });
        Timestamp::from_epoch_millis(millis)
    }
}

impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        self.0.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::{Clock, SystemClock};
    use crate::domain::Timestamp;

    #[test]
    fn the_system_clock_is_after_this_task_was_written() {
        let floor = Timestamp::new("2026-10-30T00:00:00.000Z").unwrap();
        assert!(SystemClock.now() > floor);
    }
}
