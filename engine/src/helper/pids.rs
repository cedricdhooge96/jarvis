//! The record of the process groups a helper started, so a new helper stops what a helper that
//! died left running (bounded resources, Unix only).
//!
//! A call runs in a process group of its own. When the helper ends in order, it stops every
//! group (TERM, the grace, KILL). When it is killed (SIGKILL, a crash, a power cut), nothing
//! does: a dev server or a model call keeps running and holds its memory. So the helper writes
//! one small file per running call, `<state dir>/calls/<owner>/<helper pid>-<call id>.json` (a [`PidFile`]),
//! right after the spawn, and deletes it when the call ends. The next helper of the same owner
//! reads the folder once at its start and stops the groups it names ([`leftovers`], then [`reap`]).
//!
//! The owner is the first 16 hex characters of the SHA-256 of the engine's data folder path
//! (`host::owner_of`), which the engine gives with `--owner <owner>` when it starts the helper.
//! A second Jarvis has another data folder, so another owner, and never reads these files. It
//! is a launch argument, not a frame: the helper protocol stays 10. A helper started with no
//! `--owner` (an old engine starts a new helper that way) writes and reaps nothing.
//!
//! A group is signalled only when it is surely the one that was recorded:
//! - the `boot_id` of the file is this boot's, and the start of the leader is the recorded one
//!   (a pid that another process took after a reboot or a wrap-around never matches);
//! - the leader's process group is the recorded group, which is not 0, not 1 and not the
//!   helper's own;
//! - the helper that wrote the file is not alive (a helper of the same owner that still runs,
//!   such as the one of a test connection beside the real one, keeps its files).
//!
//! A file that fails a check is deleted and signals nothing. A call that Jarvis started
//! detached (a Worker, which outlives its helper by design) is never recorded.
//!
//! Linux reads the `boot_id` from `/proc/sys/kernel/random/boot_id` and the start from field 22
//! of `/proc/<pid>/stat`. The macOS reads (`sysctl -n kern.boottime`, `ps -o lstart= -p <pid>`)
//! are compiled only: nobody ran them. On any other Unix there is no way to read a start, so
//! nothing is recorded and nothing is reaped.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rustix::process::{Pid, Signal};
use serde::{Deserialize, Serialize};

use super::stage::is_stage_name;

/// How often [`reap`] looks whether the stopped groups are gone, within the grace.
const POLL: Duration = Duration::from_millis(50);

/// What a helper wrote about the group of one running call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PidFile {
    /// The leader's pid.
    pub pid: u32,
    /// The process group, which is the leader's pid for a call the helper started.
    pub group: u32,
    /// The boot of the machine: a file of another boot names nothing that runs.
    pub boot_id: String,
    /// The leader's start, as the OS reads it: with the `boot_id` it names one process.
    pub started: String,
    /// The helper that wrote the file (0: not known, which no live helper is).
    #[serde(default)]
    pub helper: u32,
    /// That helper's start, so a helper that still runs is told from a pid that was reused.
    #[serde(default)]
    pub helper_started: String,
}

impl PidFile {
    /// The file for the call whose leader is `pid`, in group `group`, written by this helper
    /// now; none when this OS gives no boot or start.
    fn of(pid: u32, group: u32) -> Option<Self> {
        let helper = std::process::id();
        Some(Self {
            pid,
            group,
            boot_id: boot_id()?,
            started: started_of(pid)?,
            helper,
            helper_started: started_of(helper)?,
        })
    }
}

/// The folder of one owner's files under the helper's state folder.
#[must_use]
pub(crate) fn dir_of(state: &Path, owner: &str) -> PathBuf {
    state.join("calls").join(owner)
}

/// Writes the file of call `id`, whose leader is `pid` and which runs in the group `pid`
/// names.
///
/// # Errors
/// `id` is no file name, the OS gives no start for `pid` (it ended already), or the write
/// failed.
pub(crate) fn record(dir: &Path, id: &str, pid: u32) -> io::Result<()> {
    if !is_stage_name(id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the call id is no file name",
        ));
    }
    let file = PidFile::of(pid, pid)
        .ok_or_else(|| io::Error::other("no boot or start time for the call"))?;
    fs::create_dir_all(dir)?;
    fs::write(file_of(dir, id), serde_json::to_vec(&file)?)
}

/// Deletes the file of call `id`, as the call ended; none is no error.
pub(crate) fn forget(dir: &Path, id: &str) {
    if is_stage_name(id) {
        let _ = fs::remove_file(file_of(dir, id));
    }
}

/// The file of call `id` of this helper. The name holds the helper's pid as well: call ids
/// repeat (each connection counts from `c0`) and every helper of an owner shares the folder,
/// so a file named by the call id alone could be overwritten or deleted by another helper.
fn file_of(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{}-{id}.json", std::process::id()))
}

/// A file of the folder, read at the helper's start.
#[derive(Debug)]
pub(crate) struct Found {
    path: PathBuf,
    /// The file's name: the helper's pid and the call id.
    name: String,
    /// None: the file does not parse.
    file: Option<PidFile>,
}

/// The files in `dir` now. A helper takes this before it serves a request, so a call it starts
/// itself is never among them; [`reap`] then runs in the background.
#[must_use]
pub(crate) fn leftovers(dir: &Path) -> Vec<Found> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<Found> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let name = path
                .file_name()?
                .to_str()?
                .strip_suffix(".json")?
                .to_owned();
            let file = fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok());
            Some(Found { path, name, file })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// What to do with one file.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// Stop this group.
    Stop(Pid),
    /// Delete the file, signal nothing: this is why.
    Stale(&'static str),
    /// A helper that wrote it still runs: leave the file.
    Held,
}

/// Decides what to do with `file` now. Signals nothing.
fn judge(file: &PidFile) -> Verdict {
    let Some(boot) = boot_id() else {
        return Verdict::Stale("this system gives no boot id");
    };
    if file.boot_id != boot {
        return Verdict::Stale("it is from another boot");
    }
    if file.helper != 0
        && started_of(file.helper).is_some_and(|started| started == file.helper_started)
    {
        return Verdict::Held;
    }
    if started_of(file.pid).is_none_or(|started| started != file.started) {
        return Verdict::Stale("the process is gone or has another start");
    }
    let leader = i32::try_from(file.pid).ok().and_then(Pid::from_raw);
    match (leader, group_of(file.group)) {
        (Some(leader), Some(group))
            if group != rustix::process::getpgrp()
                && rustix::process::getpgid(Some(leader)) == Ok(group) =>
        {
            Verdict::Stop(group)
        }
        _ => Verdict::Stale("it is not a group of its own"),
    }
}

/// `raw` as a process group that may be signalled: never 0, 1 or a number over `i32`.
fn group_of(raw: u32) -> Option<Pid> {
    i32::try_from(raw)
        .ok()
        .filter(|&raw| raw > 1)
        .and_then(Pid::from_raw)
}

/// The reap at the helper's start: stops the groups the files of `found` name, each only when
/// it is surely the recorded one;
/// TERM to every group, then up to `grace` for them to end, then KILL to what is left; the
/// files go. Returns one line per file that was acted on, for the helper's log.
pub(crate) async fn reap(found: Vec<Found>, grace: Duration) -> Vec<String> {
    let mut lines = Vec::new();
    let mut stopping: Vec<(Pid, &Found)> = Vec::new();
    for item in &found {
        let verdict = item
            .file
            .as_ref()
            .map_or(Verdict::Stale("the file does not read as a record"), judge);
        match verdict {
            Verdict::Held => {}
            Verdict::Stale(why) => {
                lines.push(format!("dropped the record of call {}: {why}", item.name));
                let _ = fs::remove_file(&item.path);
            }
            Verdict::Stop(group) => {
                match rustix::process::kill_process_group(group, Signal::TERM) {
                    Ok(()) => stopping.push((group, item)),
                    Err(error) => {
                        lines.push(format!(
                            "call {}: its group did not take SIGTERM: {error}",
                            item.name
                        ));
                        let _ = fs::remove_file(&item.path);
                    }
                }
            }
        }
    }
    let deadline = tokio::time::Instant::now() + grace;
    while stopping.iter().any(|(group, _)| exists(*group)) && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(POLL).await;
    }
    for (group, item) in stopping {
        let killed = exists(group);
        if killed {
            // A group that ended in between is no error.
            let _ = rustix::process::kill_process_group(group, Signal::KILL);
        }
        lines.push(format!(
            "stopped the group of call {}, left by a helper that ended{}",
            item.name,
            if killed {
                " (killed after the grace)"
            } else {
                ""
            }
        ));
        let _ = fs::remove_file(&item.path);
    }
    // The owner's folder goes with its last file; a folder that holds a live helper's file stays.
    if let Some(dir) = found.first().and_then(|item| item.path.parent()) {
        let _ = fs::remove_dir(dir);
    }
    lines
}

/// Whether a process of group `group` still exists.
fn exists(group: Pid) -> bool {
    !matches!(
        rustix::process::test_kill_process_group(group),
        Err(rustix::io::Errno::SRCH)
    )
}

/// This boot's id.
#[cfg(target_os = "linux")]
fn boot_id() -> Option<String> {
    let text = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    Some(text.trim().to_owned()).filter(|id| !id.is_empty())
}

/// Process `pid`'s start: field 22 of `/proc/<pid>/stat`, in clock ticks since the boot.
#[cfg(target_os = "linux")]
fn started_of(pid: u32) -> Option<String> {
    started_field(&fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

/// Field 22 of a `/proc/<pid>/stat` line. The command name (field 2) sits in parentheses and
/// may hold spaces and parentheses, so the fields count from the last `)`: field 3 is the
/// first after it.
#[cfg(target_os = "linux")]
fn started_field(stat: &str) -> Option<String> {
    let after = stat.get(stat.rfind(')')? + 1..)?;
    after.split_whitespace().nth(19).map(str::to_owned)
}

/// This boot's time, `sysctl -n kern.boottime`. Compiled only: not run on a Mac.
#[cfg(target_os = "macos")]
fn boot_id() -> Option<String> {
    read_tool("/usr/sbin/sysctl", &["-n", "kern.boottime"])
}

/// Process `pid`'s start, `ps -o lstart= -p <pid>`. Compiled only: not run on a Mac.
#[cfg(target_os = "macos")]
fn started_of(pid: u32) -> Option<String> {
    read_tool("/bin/ps", &["-o", "lstart=", "-p", &pid.to_string()])
}

/// The one-line output of `program`, trimmed; none when it fails or prints nothing.
#[cfg(target_os = "macos")]
fn read_tool(program: &str, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let text = text.trim();
    (output.status.success() && !text.is_empty()).then(|| text.to_owned())
}

/// No other Unix gives a start we read: nothing is recorded, nothing is reaped.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn boot_id() -> Option<String> {
    None
}

/// See [`boot_id`].
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn started_of(_pid: u32) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
    use std::process::{Child, Command, ExitStatus};
    use std::sync::mpsc;
    use std::thread;

    use super::*;

    const OWNER: &str = "00112233aabbccdd";
    const OTHER_OWNER: &str = "ffeeddcc99887766";
    const SHORT: Duration = Duration::from_millis(300);

    /// A `sleep 60` in a group of its own, whose end a thread waits for (so it never stays a
    /// zombie: a zombie keeps its group alive for `kill`).
    struct Sleeper {
        pid: u32,
        ended: mpsc::Receiver<ExitStatus>,
    }

    impl Sleeper {
        fn start() -> Self {
            let mut child: Child = Command::new("sleep")
                .arg("60")
                .process_group(0)
                .spawn()
                .unwrap();
            let pid = child.id();
            let (tx, ended) = mpsc::channel();
            thread::spawn(move || {
                let _ = tx.send(child.wait().unwrap());
            });
            Self { pid, ended }
        }

        /// The signal that ended it, within a few seconds; none while it still runs.
        fn ended_by(&self) -> Option<i32> {
            self.ended
                .recv_timeout(Duration::from_secs(3))
                .ok()
                .and_then(|status| status.signal())
        }

        fn running(&self) -> bool {
            matches!(
                self.ended.recv_timeout(Duration::from_millis(300)),
                Err(mpsc::RecvTimeoutError::Timeout)
            )
        }

        /// The file that names it, for a helper that ended.
        fn file(&self) -> PidFile {
            PidFile {
                pid: self.pid,
                group: self.pid,
                boot_id: boot_id().unwrap(),
                started: started_of(self.pid).unwrap(),
                helper: 0,
                helper_started: String::new(),
            }
        }

        fn end(self) {
            let pid = Pid::from_raw(i32::try_from(self.pid).unwrap()).unwrap();
            let _ = rustix::process::kill_process_group(pid, Signal::KILL);
            let _ = self.ended.recv_timeout(Duration::from_secs(3));
        }
    }

    fn write(dir: &Path, id: &str, file: &PidFile) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let path = dir.join(format!("{id}.json"));
        fs::write(&path, serde_json::to_vec(file).unwrap()).unwrap();
        path
    }

    #[tokio::test]
    async fn a_recorded_group_of_this_boot_with_the_same_start_is_stopped() {
        let state = tempfile::tempdir().unwrap();
        let dir = dir_of(state.path(), OWNER);
        let sleeper = Sleeper::start();
        let path = write(&dir, "c1", &sleeper.file());
        let lines = reap(leftovers(&dir), SHORT).await;
        assert_eq!(sleeper.ended_by(), Some(15), "SIGTERM ended it: {lines:?}");
        assert!(!path.exists());
        assert_eq!(lines.len(), 1, "{lines:?}");
    }

    #[tokio::test]
    async fn a_group_that_ignores_term_is_killed_after_the_grace() {
        let state = tempfile::tempdir().unwrap();
        let dir = dir_of(state.path(), OWNER);
        let mut child = Command::new("sh")
            .args(["-c", "trap '' TERM; while :; do sleep 1; done"])
            .process_group(0)
            .spawn()
            .unwrap();
        let pid = child.id();
        // The trap is set a moment after the spawn.
        thread::sleep(Duration::from_millis(300));
        let file = PidFile {
            pid,
            group: pid,
            boot_id: boot_id().unwrap(),
            started: started_of(pid).unwrap(),
            helper: 0,
            helper_started: String::new(),
        };
        write(&dir, "c1", &file);
        let waiter = thread::spawn(move || child.wait().unwrap());
        let lines = reap(leftovers(&dir), SHORT).await;
        assert_eq!(waiter.join().unwrap().signal(), Some(9), "{lines:?}");
        assert!(lines[0].contains("killed after the grace"), "{lines:?}");
    }

    #[tokio::test]
    async fn a_pid_with_another_start_is_never_signalled() {
        let state = tempfile::tempdir().unwrap();
        let dir = dir_of(state.path(), OWNER);
        let sleeper = Sleeper::start();
        let mut file = sleeper.file();
        file.started.push('1');
        let path = write(&dir, "c1", &file);
        let lines = reap(leftovers(&dir), SHORT).await;
        assert!(sleeper.running(), "it was signalled: {lines:?}");
        assert!(!path.exists(), "the stale record goes");
        sleeper.end();
    }

    #[tokio::test]
    async fn another_boot_is_never_signalled() {
        let state = tempfile::tempdir().unwrap();
        let dir = dir_of(state.path(), OWNER);
        let sleeper = Sleeper::start();
        let mut file = sleeper.file();
        file.boot_id = "00000000-0000-0000-0000-000000000000".to_owned();
        let path = write(&dir, "c1", &file);
        let lines = reap(leftovers(&dir), SHORT).await;
        assert!(sleeper.running(), "it was signalled: {lines:?}");
        assert!(!path.exists());
        sleeper.end();
    }

    #[tokio::test]
    async fn another_owners_files_are_left_alone() {
        let state = tempfile::tempdir().unwrap();
        let (mine, theirs) = (
            dir_of(state.path(), OWNER),
            dir_of(state.path(), OTHER_OWNER),
        );
        let (mine_sleeper, theirs_sleeper) = (Sleeper::start(), Sleeper::start());
        write(&mine, "c1", &mine_sleeper.file());
        let other = write(&theirs, "c1", &theirs_sleeper.file());
        reap_in(&mine).await;
        assert_eq!(mine_sleeper.ended_by(), Some(15));
        assert!(theirs_sleeper.running());
        assert!(other.exists());
        theirs_sleeper.end();
    }

    /// `reap`, with a short grace.
    async fn reap_in(dir: &Path) -> Vec<String> {
        reap(leftovers(dir), SHORT).await
    }

    #[tokio::test]
    async fn the_files_of_a_helper_that_still_runs_are_left_alone() {
        let state = tempfile::tempdir().unwrap();
        let dir = dir_of(state.path(), OWNER);
        // Another helper of the same owner: a test connection beside the real helper.
        let helper = Sleeper::start();
        let call = Sleeper::start();
        let mut file = call.file();
        file.helper = helper.pid;
        file.helper_started = started_of(helper.pid).unwrap();
        let path = write(&dir, "c1", &file);
        let lines = reap_in(&dir).await;
        assert!(call.running(), "it was signalled: {lines:?}");
        assert!(path.exists(), "a live helper keeps its file");
        // The same file once that helper is gone: the group is stopped.
        helper.end();
        reap_in(&dir).await;
        assert_eq!(call.ended_by(), Some(15));
        assert!(!path.exists());
    }

    #[test]
    fn group_0_group_1_and_the_helpers_own_group_are_never_a_target() {
        let own = u32::try_from(rustix::process::getpgrp().as_raw_pid()).unwrap();
        for group in [0, 1, own] {
            let file = PidFile {
                pid: std::process::id(),
                group,
                boot_id: boot_id().unwrap(),
                started: started_of(std::process::id()).unwrap(),
                helper: 0,
                helper_started: String::new(),
            };
            assert!(
                matches!(judge(&file), Verdict::Stale(_)),
                "group {group}: {:?}",
                judge(&file)
            );
        }
    }

    #[test]
    fn a_group_that_is_not_the_leaders_is_never_a_target() {
        let sleeper = Sleeper::start();
        let mut file = sleeper.file();
        // The test's own group is not the sleeper's.
        file.group = u32::try_from(rustix::process::getpgrp().as_raw_pid()).unwrap() + 2;
        assert!(
            matches!(judge(&file), Verdict::Stale(_)),
            "{:?}",
            judge(&file)
        );
        sleeper.end();
    }

    #[tokio::test]
    async fn a_record_made_during_the_reap_survives_it_though_the_call_id_repeats() {
        let state = tempfile::tempdir().unwrap();
        let dir = dir_of(state.path(), OWNER);
        // A leftover `c1` of a helper that died, which ignores TERM: the reap waits the grace.
        let mut child = Command::new("sh")
            .args(["-c", "trap '' TERM; while :; do sleep 1; done"])
            .process_group(0)
            .spawn()
            .unwrap();
        let pid = child.id();
        thread::sleep(Duration::from_millis(300));
        let old = PidFile {
            pid,
            group: pid,
            boot_id: boot_id().unwrap(),
            started: started_of(pid).unwrap(),
            helper: 0,
            helper_started: String::new(),
        };
        let old_path = write(&dir, "c1", &old);
        let waiter = thread::spawn(move || child.wait().unwrap());
        let reaping = tokio::spawn(reap(leftovers(&dir), Duration::from_secs(1)));
        tokio::time::sleep(Duration::from_millis(200)).await;
        // This helper starts its own `c1` while the reap still waits.
        let own = Sleeper::start();
        record(&dir, "c1", own.pid).unwrap();
        let own_path = file_of(&dir, "c1");
        let lines = reaping.await.unwrap();
        assert_eq!(waiter.join().unwrap().signal(), Some(9), "{lines:?}");
        assert!(!old_path.exists(), "the leftover's record goes");
        assert!(own_path.exists(), "this helper's own c1 stays: {lines:?}");
        assert!(own.running());
        own.end();
    }

    #[tokio::test]
    async fn an_unreadable_file_is_deleted_and_signals_nothing() {
        let state = tempfile::tempdir().unwrap();
        let dir = dir_of(state.path(), OWNER);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("c1.json");
        fs::write(&path, b"{not json").unwrap();
        let note = dir.join("README");
        fs::write(&note, b"not a record").unwrap();
        let lines = reap_in(&dir).await;
        assert!(!path.exists());
        assert!(note.exists(), "a file that is no record is not touched");
        assert_eq!(lines.len(), 1, "{lines:?}");
    }

    #[test]
    fn a_record_names_the_call_and_forget_deletes_it() {
        let state = tempfile::tempdir().unwrap();
        let dir = dir_of(state.path(), OWNER);
        let sleeper = Sleeper::start();
        record(&dir, "c-1.x", sleeper.pid).unwrap();
        let file: PidFile = serde_json::from_slice(
            &fs::read(dir.join(format!("{}-c-1.x.json", std::process::id()))).unwrap(),
        )
        .unwrap();
        assert_eq!((file.pid, file.group), (sleeper.pid, sleeper.pid));
        assert_eq!(file.helper, std::process::id());
        // This helper wrote it and runs: its file is never a leftover.
        assert_eq!(judge(&file), Verdict::Held);
        forget(&dir, "c-1.x");
        assert!(
            !dir.join(format!("{}-c-1.x.json", std::process::id()))
                .exists()
        );
        sleeper.end();
    }

    #[test]
    fn an_id_that_is_no_file_name_is_not_recorded() {
        let state = tempfile::tempdir().unwrap();
        let dir = dir_of(state.path(), OWNER);
        assert!(record(&dir, "../x", std::process::id()).is_err());
        assert!(!state.path().join("x.json").exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_start_is_field_22_after_the_last_parenthesis() {
        // Field 2 holds spaces and parentheses; fields 3 to 21 are `S` and 18 numbers.
        let fields: Vec<String> = (4..=21).map(|n| n.to_string()).collect();
        let line = format!("42 (a b) c) S {} 987654 0 0", fields.join(" "));
        assert_eq!(started_field(&line).as_deref(), Some("987654"));
        assert_eq!(started_field("42 (x) S 1"), None);
        assert_eq!(started_field("no parenthesis"), None);
        // The real read agrees with the line for this very process.
        assert!(started_of(std::process::id()).is_some());
    }
}
