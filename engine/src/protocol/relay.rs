//! The frames between the shell and the UI. They live here so ts-rs exports them once.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::Event;

/// What the shell sends the UI on its channel: an engine frame or the engine's status,
/// stamped with the generation of the engine child it came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RelayFrame {
    /// The number of the engine child; `rev` is valid within one.
    pub generation: u32,
    /// The frame.
    pub frame: RelayPayload,
}

/// The two things the shell relays, told apart by `kind`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "lowercase")]
#[ts(export, rename_all = "lowercase")]
pub enum RelayPayload {
    /// A frame from the engine, unchanged.
    Event(Event),
    /// The shell's view of the engine.
    Engine(EngineStatus),
}

/// The shell's view of the engine child.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct EngineStatus {
    /// Where the engine is in its life.
    pub state: EngineState,
    /// The OS error or the engine's last stderr line, when there is one.
    pub message: Option<String>,
    /// The last lines of the engine's stderr.
    pub stderr_tail: Vec<String>,
}

/// Where the engine is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export, rename_all = "kebab-case")]
pub enum EngineState {
    /// The engine child is starting.
    Starting,
    /// The engine answered `hello`.
    Ready,
    /// The engine exited and the shell is starting it again.
    Restarting,
    /// The engine is not running and is not restarted.
    Stopped,
    /// The engine's protocol differs from the shell's.
    OutOfDate,
}
