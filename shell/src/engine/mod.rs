//! The engine child: how it is launched, when it is restarted, and the supervisor that
//! runs it and relays its frames.

mod launch;
mod policy;
mod relay;
mod supervisor;

pub use launch::{LaunchSpec, native_launch};
pub use policy::{Decision, RunRecord, StopReason, restart_decision};
pub use relay::ChannelSink;
pub use supervisor::{EngineControl, FrameSink, SendError, SnapshotLine, Supervisor};
