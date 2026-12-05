//! The `procs` frame (helper 10, bounded resources): the processes whose working folder is in
//! one of Jarvis's folders (its worktrees), for the sweep to name them by the worktree they run
//! in. It reads, never stops anything.
//!
//! Linux reads `/proc/<pid>/cwd` and `/proc/<pid>/cmdline`; macOS runs
//! `lsof -a -d cwd -Fpcn` (not run here, its parse tested on sample text); Windows cannot
//! read another process's working folder: `supported` is false, which means unknown.

use std::path::{Path, PathBuf};

use crate::host::protocol::ProcInfo;

/// Answers a `procs` frame: each process whose working folder is a root of `roots` or inside
/// one, with the first such root as asked; and whether this OS could look.
#[must_use]
pub(crate) fn procs(roots: &[PathBuf]) -> (Vec<ProcInfo>, bool) {
    // A root is compared by its real path, as the process's working folder is one.
    let real: Vec<(&PathBuf, PathBuf)> = roots
        .iter()
        .filter_map(|root| Some((root, root.canonicalize().ok()?)))
        .collect();
    let root_of = |cwd: &Path| {
        real.iter()
            .find(|(_, real)| cwd.starts_with(real))
            .map(|(root, _)| (*root).clone())
    };
    working_folders().map_or((Vec::new(), false), |seen| {
        let procs = seen
            .into_iter()
            .filter_map(|(pid, cwd, command)| {
                Some(ProcInfo {
                    pid,
                    root: root_of(&cwd)?,
                    command,
                })
            })
            .collect();
        (procs, true)
    })
}

/// Each process this helper may read, as its pid, working folder and command; none when the
/// OS gives no way to read them.
#[cfg(target_os = "linux")]
fn working_folders() -> Option<Vec<(u32, PathBuf, String)>> {
    let entries = std::fs::read_dir("/proc").ok()?;
    Some(
        entries
            .flatten()
            .filter_map(|entry| {
                let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
                let folder = entry.path();
                // Another user's process cannot be read: it is passed over.
                let cwd = std::fs::read_link(folder.join("cwd")).ok()?;
                let command = std::fs::read(folder.join("cmdline"))
                    .ok()
                    .map(|line| command_line(&line))
                    .filter(|line| !line.is_empty())
                    .or_else(|| {
                        let comm = std::fs::read_to_string(folder.join("comm")).ok()?;
                        Some(comm.trim_end().to_owned())
                    })
                    .unwrap_or_default();
                Some((pid, cwd, command))
            })
            .collect(),
    )
}

/// Each process `lsof` can read: its working folder and name.
#[cfg(target_os = "macos")]
fn working_folders() -> Option<Vec<(u32, PathBuf, String)>> {
    let out = std::process::Command::new("/usr/sbin/lsof")
        .args(["-a", "-d", "cwd", "-Fpcn"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    // `lsof` exits 1 when one process could not be read: its listing still counts.
    Some(lsof_working_folders(&String::from_utf8_lossy(&out.stdout)))
}

/// Windows and other OSes: no working folders are read.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn working_folders() -> Option<Vec<(u32, PathBuf, String)>> {
    None
}

/// `/proc/<pid>/cmdline` as one line: its NUL-separated arguments joined by spaces.
#[cfg(any(target_os = "linux", test))]
fn command_line(bytes: &[u8]) -> String {
    bytes
        .split(|&byte| byte == 0)
        .filter(|part| !part.is_empty())
        .map(String::from_utf8_lossy)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The processes of `lsof -Fpcn`'s output: a `p<pid>` line starts one, `c<name>` names it and
/// `n<path>` is its working folder (`-d cwd`).
#[cfg(any(target_os = "macos", test))]
fn lsof_working_folders(text: &str) -> Vec<(u32, PathBuf, String)> {
    let mut seen = Vec::new();
    let mut pid = None;
    let mut command = String::new();
    for line in text.lines() {
        match line.split_at_checked(1) {
            Some(("p", rest)) => {
                pid = rest.parse::<u32>().ok();
                command.clear();
            }
            Some(("c", rest)) => rest.clone_into(&mut command),
            Some(("n", rest)) => {
                if let Some(pid) = pid {
                    seen.push((pid, PathBuf::from(rest), command.clone()));
                }
            }
            _ => {}
        }
    }
    seen
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{command_line, lsof_working_folders};

    #[cfg(unix)]
    #[test]
    fn procs_finds_a_child_whose_working_folder_is_under_the_root() {
        let root = tempfile::tempdir().unwrap();
        let inside = root.path().join("src");
        std::fs::create_dir(&inside).unwrap();
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .current_dir(&inside)
            .spawn()
            .unwrap();
        let elsewhere = tempfile::tempdir().unwrap();

        let (procs, supported) =
            super::procs(&[elsewhere.path().to_path_buf(), root.path().to_path_buf()]);
        let found = procs.iter().find(|proc| proc.pid == child.id()).cloned();
        let _ = child.kill();
        let _ = child.wait();

        assert!(supported);
        let found = found.expect("the child is found by its working folder");
        assert_eq!(found.root, root.path());
        if cfg!(target_os = "linux") {
            assert_eq!(found.command, "sleep 30");
        }
        assert!(
            !procs.iter().any(|proc| proc.root == elsewhere.path()),
            "nothing runs in the other root"
        );
    }

    #[test]
    fn a_command_line_joins_its_arguments() {
        assert_eq!(command_line(b"npm\0run\0dev\0"), "npm run dev");
        assert_eq!(command_line(b""), "");
    }

    #[test]
    fn lsof_gives_each_process_its_working_folder_and_name() {
        let text = "p101\ncnode\nfcwd\nn/home/user/code/acme-demo/.claude/worktrees/gh-7\np102\ncbash\nfcwd\nn/\n";
        assert_eq!(
            lsof_working_folders(text),
            [
                (
                    101,
                    PathBuf::from("/home/user/code/acme-demo/.claude/worktrees/gh-7"),
                    "node".to_owned()
                ),
                (102, PathBuf::from("/"), "bash".to_owned()),
            ]
        );
    }
}
