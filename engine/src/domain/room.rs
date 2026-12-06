//! A machine's room: the free disk under each folder Jarvis works in and the free memory, as
//! the helper's `room` frame reads them (bounded resources, Task 6), and the floors that judge
//! it (Task 9): [`low`] says whether new work on the machine waits, and why ([`Low`]). Running
//! work is never stopped by a floor; only a start, a build call and a dev server's start wait.
//!
//! The disk floor is the smaller of [`DISK_FLOOR_BYTES`] and [`DISK_FLOOR_PERCENT`] of the disk,
//! on each folder read (a 64 GB disk would else wait for ever); the memory floor is
//! [`MEMORY_FLOOR_BYTES`] available, or high memory pressure. A disk or the memory a read left
//! out is unknown, never room and never low: [`Room::after`] keeps the last read of a disk the
//! helper added beyond the folders asked (in WSL the Windows drive, before the helper's
//! background read lands) and of the memory; a folder no read asks for any more is gone.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::question::StartWait;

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

/// The disk floor's bytes: a disk with less free than this, or than [`DISK_FLOOR_PERCENT`] of
/// it when that is less, holds new work.
pub(crate) const DISK_FLOOR_BYTES: u64 = 10 * 1_000_000_000;

/// The disk floor's share of the disk, in percent.
pub(crate) const DISK_FLOOR_PERCENT: u64 = 5;

/// The memory floor: with less available than this, new work waits.
pub(crate) const MEMORY_FLOOR_BYTES: u64 = 2 * 1_000_000_000;

/// Why a machine holds new work: its first disk under the floor, else its memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Low {
    /// A folder's disk has less free than its floor ([`disk_floor`]).
    Disk {
        /// The folder whose disk is low.
        folder: PathBuf,
        /// Its free bytes.
        free: u64,
    },
    /// The memory has less available than [`MEMORY_FLOOR_BYTES`], or its pressure is high.
    Memory {
        /// The available bytes.
        available: u64,
    },
}

impl Low {
    /// What a start waits for under this floor: `disk` (DISK FULL) or `memory` (LOW MEMORY).
    #[must_use]
    pub(crate) fn wait(&self) -> StartWait {
        match self {
            Self::Disk { .. } => StartWait::Disk,
            Self::Memory { .. } => StartWait::Memory,
        }
    }
}

/// The floor of a disk of `total` bytes: the smaller of [`DISK_FLOOR_BYTES`] and
/// [`DISK_FLOOR_PERCENT`] of it.
#[must_use]
pub(crate) fn disk_floor(total: u64) -> u64 {
    DISK_FLOOR_BYTES.min(total.saturating_mul(DISK_FLOOR_PERCENT) / 100)
}

/// Whether `room` holds new work, and why: the first disk under its floor first, then the
/// memory under [`MEMORY_FLOOR_BYTES`] or under high pressure. None while every disk and the
/// memory read are above their floors, and for what the read left out (unknown, never low).
#[must_use]
pub(crate) fn low(room: &Room) -> Option<Low> {
    let disk = room
        .disks
        .iter()
        .find(|disk| disk.free < disk_floor(disk.total))
        .map(|disk| Low::Disk {
            folder: disk.folder.clone(),
            free: disk.free,
        });
    disk.or_else(|| {
        room.memory
            .filter(|memory| memory.available < MEMORY_FLOOR_BYTES || memory.pressure_high)
            .map(|memory| Low::Memory {
                available: memory.available,
            })
    })
}

impl Room {
    /// This read of the folders `asked`, with what it left out taken from `before`, the last
    /// read and the folders it asked: a disk `before` held that neither read asked and this
    /// one did not answer (the helper's own extra disk: in WSL the Windows drive, which it
    /// reads in the background), and the memory when this read has none. A folder asked and
    /// not answered is left out: its disk is unknown. A folder no read asks for any more (its
    /// clones moved) is gone. So a read that leaves a disk out never lifts a hold that disk
    /// made, and makes none; how long a kept read may live is the caller's
    /// (`work::room`'s limit).
    #[must_use]
    pub fn after(mut self, before: Option<(&Self, &[PathBuf])>, asked: &[PathBuf]) -> Self {
        let Some((before, asked_before)) = before else {
            return self;
        };
        let answered = |folder: &Path| self.disks.iter().any(|disk| disk.folder == folder);
        let kept: Vec<DiskRoom> = before
            .disks
            .iter()
            .filter(|disk| {
                !asked.contains(&disk.folder)
                    && !asked_before.contains(&disk.folder)
                    && !answered(&disk.folder)
            })
            .cloned()
            .collect();
        self.disks.extend(kept);
        if self.memory.is_none() {
            self.memory = before.memory;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;

    fn disk(folder: &str, free_gb: u64, total_gb: u64) -> DiskRoom {
        DiskRoom {
            folder: PathBuf::from(folder),
            free: free_gb * GB,
            total: total_gb * GB,
        }
    }

    fn memory(available: u64, pressure_high: bool) -> MemoryRoom {
        MemoryRoom {
            available,
            total: 16 * GB,
            pressure_high,
        }
    }

    fn on_disk(disk: DiskRoom) -> Room {
        Room {
            disks: vec![disk],
            memory: Some(memory(8 * GB, false)),
        }
    }

    /// §9: the disk floor is the smaller of 10 GB and 5 % of the disk, so a 64 GB disk does
    /// not wait for ever.
    #[test]
    fn the_disk_floor_is_ten_gb_or_five_percent_whichever_is_less() {
        let big = disk("/home/user/Repositories", 9, 2_000);
        assert_eq!(
            low(&on_disk(big)),
            Some(Low::Disk {
                folder: PathBuf::from("/home/user/Repositories"),
                free: 9 * GB
            }),
            "2 TB: the floor is 10 GB"
        );
        assert_eq!(
            low(&on_disk(disk("/home/user/Repositories", 4, 64))),
            None,
            "64 GB: the floor is 3.2 GB"
        );
        assert!(matches!(
            low(&on_disk(disk("/home/user/Repositories", 3, 64))),
            Some(Low::Disk { .. })
        ));
    }

    #[test]
    fn high_pressure_is_low_memory() {
        let room = |memory| Room {
            disks: vec![disk("/home/user/Repositories", 100, 500)],
            memory: Some(memory),
        };
        assert_eq!(
            low(&room(memory(8 * GB, true))),
            Some(Low::Memory { available: 8 * GB })
        );
        assert_eq!(
            low(&room(memory(GB, false))),
            Some(Low::Memory { available: GB }),
            "under 2 GB available"
        );
        assert_eq!(low(&room(memory(3 * GB, false))), None);
    }

    /// The disk first: a machine low on both waits for its disk.
    #[test]
    fn a_low_disk_is_named_before_low_memory() {
        let room = Room {
            disks: vec![disk("/home/user/Repositories", 1, 500)],
            memory: Some(memory(GB, true)),
        };
        assert!(matches!(low(&room), Some(Low::Disk { .. })));
    }

    /// Task 6's carry: in WSL the first replies leave the Windows drive out. A drive never read
    /// makes no hold; a drive read low stays low while later replies leave it out; a folder
    /// asked and not answered is unknown.
    #[test]
    fn a_disk_a_read_left_out_is_unknown_never_room() {
        let asked = [PathBuf::from("/home/user/Repositories")];
        let first = on_disk(disk("/home/user/Repositories", 100, 500));
        assert_eq!(low(&first.clone().after(None, &asked)), None);

        let full_drive = Room {
            disks: vec![
                disk("/home/user/Repositories", 100, 500),
                disk("/mnt/c", 1, 500),
            ],
            memory: Some(memory(8 * GB, false)),
        };
        let without_it = first.clone().after(Some((&full_drive, &asked)), &asked);
        assert_eq!(without_it.disks.len(), 2, "the drive's last read is kept");
        assert!(matches!(low(&without_it), Some(Low::Disk { .. })));

        let unanswered = Room {
            disks: Vec::new(),
            memory: None,
        }
        .after(Some((&first, &asked)), &asked);
        assert_eq!(unanswered.disks, Vec::new(), "an asked folder left out");
        assert_eq!(unanswered.memory, first.memory, "the memory's last read");
    }

    /// Fix round 1 (I1): only a disk the helper added beyond the folders asked (the WSL
    /// Windows drive) is kept; a folder no read asks for any more (the clones moved) is gone,
    /// so its full disk holds nothing.
    #[test]
    fn a_folder_no_longer_asked_for_holds_nothing() {
        let old = [PathBuf::from("/home/user/old")];
        let before = on_disk(disk("/home/user/old", 1, 500));
        assert!(low(&before).is_some());
        let new = [PathBuf::from("/home/user/new")];
        let now = on_disk(disk("/home/user/new", 200, 500)).after(Some((&before, &old)), &new);
        assert_eq!(low(&now), None);
        assert_eq!(now.disks, vec![disk("/home/user/new", 200, 500)]);
    }
}
