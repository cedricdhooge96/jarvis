//! A machine's room: the free disk under each folder Jarvis works in and the free memory, as
//! the helper's `room` frame reads them (bounded resources, Task 6). Plain data here; the
//! floors that judge it come later in this file (Task 9).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// What a machine has free now.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Room {
    /// One per folder asked whose disk could be read, in the request's order; in WSL also the
    /// Windows drive that holds the distro's disk, last.
    pub disks: Vec<DiskRoom>,
    /// The machine's memory; none when it could not be read.
    pub memory: Option<MemoryRoom>,
}

/// The disk that holds one folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskRoom {
    /// The folder.
    pub folder: PathBuf,
    /// Bytes free to an unprivileged user.
    pub free: u64,
    /// The disk's size in bytes.
    pub total: u64,
}

/// A machine's memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRoom {
    /// Bytes a new process can have without swapping.
    pub available: u64,
    /// The memory's size in bytes (in WSL, the VM's limit).
    pub total: u64,
    /// The system says memory is short now (Linux: `full avg10` of `/proc/pressure/memory` at
    /// 5 % or more; macOS: a pressure level of warning or worse; Windows: never).
    pub pressure_high: bool,
}
