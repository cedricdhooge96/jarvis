//! A fixture: one named HUD state, the file the engine seeds from and the UI loads.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::domain::{HudState, InboxEntry, Timestamp};

/// The content of a `fixtures/<name>.json` file: `{now, hud, inbox}`.
///
/// Every reader pins its clock to `now`: the engine's seed (an injected clock) and the
/// UI's `FixtureTransport`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Fixture {
    /// The instant the fixture is set at.
    pub now: Timestamp,
    /// The `hud/state` doc.
    pub hud: HudState,
    /// The inbox docs, each with its id.
    pub inbox: Vec<InboxEntry>,
}
