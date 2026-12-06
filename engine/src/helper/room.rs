//! The `room` and `sizes` frames (helper 10, bounded resources): what a machine has free, and
//! what Jarvis's folders take.
//!
//! `room` reads the disk of each folder asked (`statvfs` on Unix, `GetDiskFreeSpaceExW` on
//! Windows) and the memory: Linux `/proc/meminfo` and `/proc/pressure/memory`; macOS `sysctl`
//! (not run here, its parse tested on sample text); Windows `GlobalMemoryStatusEx`. In WSL the
//! distro's disk is a file on a Windows drive: [`wsl_windows_drive`] finds that drive with
//! `powershell.exe` (F13) in the background, [`WindowsDrive`] keeps its answer (a failed read is
//! tried again), and `room` reads it through `/mnt/<letter>` at each call once it is known.
//!
//! `sizes` walks a path inside a clone of the last scan and never follows a link; the request's
//! walks share [`SIZES_LIMIT`]. [`walk`] is the stage folder's walk too.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use super::exec::{Refusal, inside_a_clone};
use super::read::resolve;
use crate::domain::room::{DiskRoom, MemoryRoom, Room};
use crate::host::protocol::HelperErrorCode;

/// How long all the walks of one `sizes` request may take; a walk past it is unknown.
pub(crate) const SIZES_LIMIT: Duration = Duration::from_secs(10);

/// `full avg10` of `/proc/pressure/memory` from which memory is short (the plan's call: tasks
/// stalled on memory 5 % of the last 10 s).
#[cfg(any(target_os = "linux", test))]
const PRESSURE_HIGH_FROM: f64 = 5.0;

/// The macOS memory pressure level from which memory is short: 2 is warning, 4 critical.
#[cfg(any(target_os = "macos", test))]
const MACOS_PRESSURE_WARN: u64 = 2;

/// What `room` answers: the disk of each folder of `folders` (a folder whose disk cannot be
/// read is left out), then `windows_drive`'s when given, and the memory.
#[must_use]
pub(crate) fn room(folders: &[PathBuf], windows_drive: Option<&Path>) -> Room {
    let disks = folders
        .iter()
        .map(PathBuf::as_path)
        .chain(windows_drive)
        .filter_map(disk_room)
        .collect();
    Room {
        disks,
        memory: memory(),
    }
}

/// The disk that holds `folder`; none when it cannot be read.
#[cfg(unix)]
fn disk_room(folder: &Path) -> Option<DiskRoom> {
    let stat = rustix::fs::statvfs(folder).ok()?;
    Some(DiskRoom {
        folder: folder.to_path_buf(),
        free: stat.f_bavail.saturating_mul(stat.f_frsize),
        total: stat.f_blocks.saturating_mul(stat.f_frsize),
    })
}

/// The disk that holds `folder`; none when it cannot be read.
#[cfg(windows)]
fn disk_room(folder: &Path) -> Option<DiskRoom> {
    use std::os::windows::ffi::OsStrExt as _;

    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let wide: Vec<u16> = folder
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let (mut free, mut total, mut all_free) = (0_u64, 0_u64, 0_u64);
    // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the call, and each out
    // pointer is a live `u64` the call writes once.
    let read = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &raw mut free,
            &raw mut total,
            &raw mut all_free,
        )
    };
    (read != 0).then(|| DiskRoom {
        folder: folder.to_path_buf(),
        free,
        total,
    })
}

/// The machine's memory on Linux: `/proc/meminfo` and the memory pressure (no pressure file:
/// not high).
#[cfg(target_os = "linux")]
fn memory() -> Option<MemoryRoom> {
    let (available, total) = meminfo(&fs::read_to_string("/proc/meminfo").ok()?)?;
    let pressure_high =
        fs::read_to_string("/proc/pressure/memory").is_ok_and(|text| pressure_high(&text));
    Some(MemoryRoom {
        available,
        total,
        pressure_high,
    })
}

/// The machine's memory on macOS: `sysctl` of its size, the share free and the pressure level.
#[cfg(target_os = "macos")]
fn memory() -> Option<MemoryRoom> {
    let out = std::process::Command::new("/usr/sbin/sysctl")
        .args([
            "-n",
            "hw.memsize",
            "kern.memorystatus_level",
            "kern.memorystatus_vm_pressure_level",
        ])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| sysctl_memory(&String::from_utf8_lossy(&out.stdout)))
        .flatten()
}

/// The machine's memory on Windows: `GlobalMemoryStatusEx`; Windows says no pressure.
#[cfg(windows)]
fn memory() -> Option<MemoryRoom> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: u32::try_from(std::mem::size_of::<MEMORYSTATUSEX>()).ok()?,
        ..MEMORYSTATUSEX::default()
    };
    // SAFETY: `status` is a live `MEMORYSTATUSEX` whose `dwLength` is its size, as the call
    // asks.
    let read = unsafe { GlobalMemoryStatusEx(&raw mut status) };
    (read != 0).then_some(MemoryRoom {
        available: status.ullAvailPhys,
        total: status.ullTotalPhys,
        pressure_high: false,
    })
}

/// Another OS: its memory is not read.
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn memory() -> Option<MemoryRoom> {
    None
}

/// `MemAvailable` and `MemTotal` of `/proc/meminfo`'s text, in bytes.
#[cfg(any(target_os = "linux", test))]
fn meminfo(text: &str) -> Option<(u64, u64)> {
    let kib = |key: &str| {
        text.lines().find_map(|line| {
            let rest = line.strip_prefix(key)?.strip_prefix(':')?;
            let number = rest.trim().strip_suffix("kB")?.trim();
            number.parse::<u64>().ok()?.checked_mul(1024)
        })
    };
    Some((kib("MemAvailable")?, kib("MemTotal")?))
}

/// Whether `/proc/pressure/memory`'s `full avg10` is at [`PRESSURE_HIGH_FROM`] or more.
#[cfg(any(target_os = "linux", test))]
fn pressure_high(text: &str) -> bool {
    text.lines()
        .filter_map(|line| line.strip_prefix("full "))
        .flat_map(str::split_whitespace)
        .filter_map(|field| field.strip_prefix("avg10="))
        .filter_map(|value| value.parse::<f64>().ok())
        .any(|avg10| avg10 >= PRESSURE_HIGH_FROM)
}

/// The memory `sysctl -n hw.memsize kern.memorystatus_level kern.memorystatus_vm_pressure_level`
/// printed: the size, the percent free (`available = size × level / 100`) and the pressure
/// level, one per line.
#[cfg(any(target_os = "macos", test))]
fn sysctl_memory(text: &str) -> Option<MemoryRoom> {
    let mut numbers = text.lines().map(|line| line.trim().parse::<u64>().ok());
    let (total, level, pressure) = (numbers.next()??, numbers.next()??, numbers.next()??);
    let available = u64::try_from(u128::from(total) * u128::from(level.min(100)) / 100).ok()?;
    Some(MemoryRoom {
        available,
        total,
        pressure_high: pressure >= MACOS_PRESSURE_WARN,
    })
}

/// The PowerShell that lists each WSL distro of the Windows user as `<name>\t<BasePath>`, one
/// per line: fixed text, no value of the helper's in it (the distro is picked in Rust).
pub(crate) const WSL_DISTROS_SCRIPT: &str = r"Get-ChildItem -Path HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss | ForEach-Object { $p = Get-ItemProperty -Path $_.PSPath; [string]$p.DistributionName + [char]9 + [string]$p.BasePath }";

/// Where `powershell.exe` is when Windows' folders are not on the distro's `PATH`.
const POWERSHELL_AT: &str = "/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe";

/// How long the PowerShell read may take.
const POWERSHELL_TIMEOUT: Duration = Duration::from_secs(10);

/// In WSL, the Windows drive that holds this distro's disk, as `/mnt/<letter>`: none when
/// `$WSL_DISTRO_NAME` is unset or PowerShell's listing names no such distro (an answer, kept).
///
/// # Errors
/// Why there is no answer: PowerShell was not found, failed or did not answer within
/// [`POWERSHELL_TIMEOUT`]; [`WindowsDrive`] tries again at a later `room`.
pub(crate) async fn wsl_windows_drive() -> Result<Option<PathBuf>, String> {
    let Ok(distro) = std::env::var("WSL_DISTRO_NAME") else {
        return Ok(None);
    };
    let programs = [OsStr::new("powershell.exe"), OsStr::new(POWERSHELL_AT)];
    let listing = powershell_listing(&programs, POWERSHELL_TIMEOUT).await?;
    let drive = drive_of(&listing, &distro);
    tracing::debug!(
        found = drive.is_some(),
        "the Windows drive of the distro's disk"
    );
    Ok(drive)
}

/// [`WSL_DISTROS_SCRIPT`]'s output from the first of `programs` that is there: the next one is
/// tried only when one is not found, never after a timeout or a failed exit.
///
/// # Errors
/// None of `programs` is there, or the one found could not run, exited non-zero or ran past
/// `limit` (it is killed).
async fn powershell_listing(programs: &[&OsStr], limit: Duration) -> Result<String, String> {
    for program in programs {
        let mut command = tokio::process::Command::new(program);
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                WSL_DISTROS_SCRIPT,
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        let child = match command.spawn() {
            Ok(child) => child,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("powershell did not run: {error}")),
        };
        return match tokio::time::timeout(limit, child.wait_with_output()).await {
            Err(_) => Err(format!("powershell did not answer within {limit:?}")),
            Ok(Err(error)) => Err(format!("powershell did not run: {error}")),
            Ok(Ok(out)) if !out.status.success() => {
                Err(format!("powershell failed: {}", out.status))
            }
            Ok(Ok(out)) => Ok(String::from_utf8_lossy(&out.stdout).into_owned()),
        };
    }
    Err("powershell.exe was not found".to_owned())
}

/// What the helper knows of the WSL Windows drive (see [`wsl_windows_drive`]). It is read in
/// the background, so a `room` never waits for it: until it is known, `room` answers without
/// that drive. Only an answer is kept; a read that failed or timed out is tried again at the
/// next `room`.
#[derive(Debug, Default)]
pub(crate) struct WindowsDrive {
    state: DriveState,
}

#[derive(Debug, Default)]
enum DriveState {
    /// Never read, or the last read gave no answer.
    #[default]
    Unread,
    /// A read runs.
    Reading,
    /// The answer: the drive, or none (no distro name, or not in the listing).
    Known(Option<PathBuf>),
}

impl WindowsDrive {
    /// The drive a `room` reads now (none until it is known), and whether a read is to start
    /// now: once per [`WindowsDrive::read_ended`] that gave no answer, never while one runs.
    pub(crate) fn for_room(&mut self) -> (Option<PathBuf>, bool) {
        match &self.state {
            DriveState::Known(drive) => (drive.clone(), false),
            DriveState::Reading => (None, false),
            DriveState::Unread => {
                self.state = DriveState::Reading;
                (None, true)
            }
        }
    }

    /// The end of a read: an answer is kept; a failure leaves the drive unread.
    pub(crate) fn read_ended(&mut self, read: Result<Option<PathBuf>, String>) {
        self.state = match read {
            Ok(drive) => DriveState::Known(drive),
            Err(reason) => {
                tracing::debug!(reason, "no Windows drive in the room yet: read again later");
                DriveState::Unread
            }
        };
    }
}

/// `distro`'s drive in [`WSL_DISTROS_SCRIPT`]'s `listing`, as `/mnt/<letter>`: its `BasePath`
/// starts with `<letter>:`, after a `\\?\` it may carry.
fn drive_of(listing: &str, distro: &str) -> Option<PathBuf> {
    let base = listing.lines().find_map(|line| {
        let (name, base) = line.trim_end_matches('\r').split_once('\t')?;
        (name == distro).then_some(base)
    })?;
    let base = base.strip_prefix(r"\\?\").unwrap_or(base);
    let mut chars = base.chars();
    match (chars.next(), chars.next()) {
        (Some(letter), Some(':')) if letter.is_ascii_alphabetic() => {
            Some(Path::new("/mnt").join(letter.to_ascii_lowercase().to_string()))
        }
        _ => None,
    }
}

/// What a walk found under a path: the bytes of its files, and its newest change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Walked {
    /// The bytes of the regular files, links not followed.
    pub bytes: u64,
    /// The newest modification time of the path or of anything under it.
    pub modified: Option<SystemTime>,
}

/// Walks `path` without following a link (a link counts no bytes and is never entered); none
/// when `path` is not there, or `deadline` passed before the walk ended. A folder inside that
/// cannot be read is passed over.
pub(crate) fn walk(path: &Path, deadline: Option<Instant>) -> Option<Walked> {
    let meta = fs::symlink_metadata(path).ok()?;
    let mut walked = Walked {
        bytes: if meta.is_file() { meta.len() } else { 0 },
        modified: meta.modified().ok(),
    };
    if !meta.is_dir() {
        return Some(walked);
    }
    let mut folders = vec![path.to_path_buf()];
    while let Some(folder) = folders.pop() {
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return None;
        }
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            // `DirEntry::metadata` does not follow a link.
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            walked.modified = walked.modified.max(meta.modified().ok());
            if meta.is_dir() {
                folders.push(entry.path());
            } else if meta.is_file() {
                walked.bytes = walked.bytes.saturating_add(meta.len());
            }
        }
    }
    Some(walked)
}

/// Answers a `sizes` frame: the bytes under each path, in order (see [`walk`]); the walks share
/// `limit`, and each one past it is none.
///
/// # Errors
/// `refused` when a path is relative, has a `..`, or is not in a clone of `clones` (the last
/// scan's, canonical). A path is placed by its folder: a link at the path itself is measured as
/// a link, never followed to where it points.
pub(crate) fn sizes(
    paths: &[PathBuf],
    clones: &[PathBuf],
    limit: Duration,
) -> Result<Vec<Option<u64>>, Refusal> {
    let placed = paths
        .iter()
        .map(|path| placed_in_a_clone(path, clones))
        .collect::<Result<Vec<_>, _>>()?;
    let deadline = Instant::now() + limit;
    Ok(placed
        .iter()
        .map(|path| walk(path, Some(deadline)).map(|walked| walked.bytes))
        .collect())
}

/// `path` with its folder canonical and its last part as it is, when that is in a clone.
fn placed_in_a_clone(path: &Path, clones: &[PathBuf]) -> Result<PathBuf, Refusal> {
    let refused = |why: &str| {
        Refusal::new(
            HelperErrorCode::Refused,
            format!("{}: {why}", path.display()),
        )
    };
    if !path.is_absolute() {
        return Err(refused("not an absolute path"));
    }
    if path
        .components()
        .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(refused("a `..` component"));
    }
    let placed = match (path.parent(), path.file_name()) {
        (Some(folder), Some(name)) => resolve(folder).join(name),
        _ => resolve(path),
    };
    if inside_a_clone(&placed, clones) {
        Ok(placed)
    } else {
        Err(refused("not in a scanned clone"))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    #[cfg(unix)]
    use std::path::Path;
    use std::path::PathBuf;
    use std::time::Duration;

    use super::{WindowsDrive, drive_of, meminfo, pressure_high, room, sizes, sysctl_memory};
    use crate::domain::room::MemoryRoom;
    #[cfg(unix)]
    use crate::host::protocol::HelperErrorCode;

    #[test]
    fn room_reads_this_machines_disk_and_memory() {
        let folder = tempfile::tempdir().unwrap();
        let room = room(&[folder.path().to_path_buf()], None);
        let [disk] = room.disks.as_slice() else {
            panic!("one disk per folder: {room:?}");
        };
        assert_eq!(disk.folder, folder.path());
        assert!(disk.total > 0 && disk.free <= disk.total, "{disk:?}");
        // Memory is read on Linux, macOS and Windows, the OSes Jarvis runs on.
        let memory = room.memory.expect("this machine's memory");
        assert!(
            memory.total > 0 && memory.available <= memory.total,
            "{memory:?}"
        );
    }

    #[test]
    fn a_folder_whose_disk_cannot_be_read_is_left_out() {
        let gone = tempfile::tempdir().unwrap().path().join("gone");
        assert_eq!(room(&[gone], None).disks, []);
    }

    #[test]
    fn meminfo_gives_available_and_total_in_bytes() {
        let text =
            "MemTotal:       16303596 kB\nMemFree:         1000 kB\nMemAvailable:    8151798 kB\n";
        assert_eq!(meminfo(text), Some((8_151_798 * 1024, 16_303_596 * 1024)));
        assert_eq!(meminfo("MemTotal: 1 kB\n"), None, "no MemAvailable");
    }

    #[test]
    fn pressure_is_high_from_a_full_avg10_of_5() {
        let at = |full: &str| {
            format!(
                "some avg10=40.00 avg60=1.00 avg300=0.50 total=1\nfull avg10={full} avg60=0.00 avg300=0.00 total=0\n"
            )
        };
        assert!(!pressure_high(&at("4.99")), "`some` never counts");
        assert!(pressure_high(&at("5.00")));
        assert!(pressure_high(&at("12.30")));
        assert!(!pressure_high(""));
    }

    #[test]
    fn sysctl_gives_the_free_share_of_memory_and_the_pressure_level() {
        assert_eq!(
            sysctl_memory("17179869184\n25\n1\n"),
            Some(MemoryRoom {
                available: 4_294_967_296,
                total: 17_179_869_184,
                pressure_high: false,
            })
        );
        assert!(sysctl_memory("17179869184\n25\n2\n").unwrap().pressure_high);
        assert!(sysctl_memory("17179869184\n25\n4\n").unwrap().pressure_high);
        assert_eq!(sysctl_memory("17179869184\n25\n"), None);
    }

    #[test]
    fn the_windows_drive_is_the_distros_base_path_letter() {
        let listing = "Ubuntu\tC:\\Users\\user\\AppData\\Local\\wsl\\{00000000-0000-0000-0000-000000000001}\r\n\
                       Debian\t\\\\?\\D:\\wsl\\debian\r\n\
                       broken\tnot a path\r\n";
        assert_eq!(drive_of(listing, "Ubuntu"), Some(PathBuf::from("/mnt/c")));
        assert_eq!(drive_of(listing, "Debian"), Some(PathBuf::from("/mnt/d")));
        assert_eq!(drive_of(listing, "broken"), None);
        assert_eq!(
            drive_of(listing, "Ubuntu-24.04"),
            None,
            "an exact name only"
        );
        assert_eq!(drive_of("", "Ubuntu"), None);
    }

    /// Fix round 1: the drive is read in the background, so a `room` never waits for it, and
    /// only an answer is kept.
    #[test]
    fn a_drive_read_that_gave_no_answer_is_tried_again_and_room_never_waits_for_it() {
        let mut drive = WindowsDrive::default();
        assert_eq!(
            drive.for_room(),
            (None, true),
            "the first room starts a read"
        );
        assert_eq!(
            drive.for_room(),
            (None, false),
            "one read at a time; no wait"
        );
        drive.read_ended(Err("powershell did not answer within 10s".to_owned()));
        assert_eq!(drive.for_room(), (None, true), "a failed read is not kept");
        drive.read_ended(Ok(Some(PathBuf::from("/mnt/c"))));
        assert_eq!(drive.for_room(), (Some(PathBuf::from("/mnt/c")), false));
        let mut unnamed = WindowsDrive::default();
        let _ = unnamed.for_room();
        unnamed.read_ended(Ok(None));
        assert_eq!(
            unnamed.for_room(),
            (None, false),
            "no such distro is an answer"
        );
    }

    /// A fake `powershell.exe`: a shell script in `folder` that runs `body`.
    #[cfg(unix)]
    fn fake_powershell(folder: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt as _;
        let path = folder.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_listing_comes_from_the_first_powershell_found() {
        let folder = tempfile::tempdir().unwrap();
        let found = fake_powershell(folder.path(), "ps", r"printf 'Ubuntu\tC:\\wsl\r\n'");
        let missing = folder.path().join("not-there");
        let listing = super::powershell_listing(
            &[missing.as_os_str(), found.as_os_str()],
            Duration::from_secs(10),
        )
        .await
        .unwrap();
        assert_eq!(drive_of(&listing, "Ubuntu"), Some(PathBuf::from("/mnt/c")));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_powershell_past_its_time_or_failing_is_no_answer_and_none_other_is_tried() {
        let folder = tempfile::tempdir().unwrap();
        let marker = folder.path().join("second-ran");
        let second = fake_powershell(
            folder.path(),
            "second",
            &format!("touch '{}'; printf 'Ubuntu\tC:\\wsl\n'", marker.display()),
        );
        let slow = fake_powershell(folder.path(), "slow", "sleep 5");
        let failing = fake_powershell(
            folder.path(),
            "failing",
            "printf 'Ubuntu\tC:\\wsl\n'; exit 3",
        );
        for first in [&slow, &failing] {
            let read = super::powershell_listing(
                &[first.as_os_str(), second.as_os_str()],
                Duration::from_millis(500),
            )
            .await;
            assert!(read.is_err(), "{first:?}: {read:?}");
        }
        assert!(
            !marker.exists(),
            "the next program is tried only when one is not there"
        );
        let none = super::powershell_listing(
            &[folder.path().join("x").as_os_str()],
            Duration::from_secs(1),
        )
        .await;
        assert!(none.is_err(), "no powershell is no answer: {none:?}");
    }

    #[cfg(unix)]
    fn write(path: &Path, bytes: usize) {
        fs::write(path, vec![b'x'; bytes]).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn sizes_never_follows_a_link_and_refuses_a_path_outside_the_clones() {
        let root = tempfile::tempdir().unwrap();
        let clone = root.path().join("acme-demo");
        let worktree = clone.join(".claude").join("worktrees").join("gh-7");
        fs::create_dir_all(worktree.join("src")).unwrap();
        write(&worktree.join("a.txt"), 5);
        write(&worktree.join("src").join("b.txt"), 7);
        let outside = root.path().join("outside");
        fs::create_dir(&outside).unwrap();
        write(&outside.join("big.bin"), 4096);
        std::os::unix::fs::symlink(&outside, worktree.join("out")).unwrap();
        std::os::unix::fs::symlink(&outside, clone.join("out-link")).unwrap();
        let clones = [clone.canonicalize().unwrap()];

        let measured = sizes(
            &[worktree.clone(), clone.join("out-link"), clone.join("gone")],
            &clones,
            Duration::from_secs(10),
        )
        .unwrap();
        assert_eq!(measured, [Some(12), Some(0), None]);

        for refused in [
            outside.clone(),
            clone.join("..").join("outside"),
            PathBuf::from("rel"),
        ] {
            let error = sizes(
                &[worktree.clone(), refused.clone()],
                &clones,
                Duration::from_secs(10),
            )
            .unwrap_err();
            assert_eq!(error.code, HelperErrorCode::Refused, "{refused:?}");
        }
    }

    #[test]
    fn a_walk_past_the_limit_is_unknown() {
        let clone = tempfile::tempdir().unwrap();
        fs::create_dir(clone.path().join("w")).unwrap();
        let clones = [clone.path().canonicalize().unwrap()];
        let measured = sizes(&[clone.path().join("w")], &clones, Duration::ZERO).unwrap();
        assert_eq!(measured, [None]);
    }
}
