//! Fakes for the engine's tests and `e2e-app`: the fake GitHub, the fake `claude`, the fake
//! command reviewer, the fake installer, the fake Tailscale and the stub `ssh`; and [`proc`],
//! the process helpers the engine's tests share.
//! Test-only: never a dependency of the shell or of the engine's normal dependencies, never
//! bundled.

pub mod claude;
pub mod github;
pub mod installer;
#[cfg(unix)]
pub mod proc;
pub mod reviewer;
pub mod ssh;
pub mod tailscale;
pub mod workers;
