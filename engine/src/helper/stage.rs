//! The `stage` frame: attachment bytes written under
//! `<state dir>/attachments/<folder>/<name>`, for a Worker's prompt to name (spec Section 8);
//! since helper 10 (bounded resources) `stages`, each folder there with its size and last
//! change, and `unstage`, one folder deleted (a QA run's once its screenshots are read).
//!
//! `<state dir>` is `$XDG_STATE_HOME/jarvis-app`, else `<home>/.local/state/jarvis-app`, on
//! every host OS: the helper's own folder, not the engine's data folder.

use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::exec::Refusal;
use super::room::walk;
use crate::host::protocol::{HelperErrorCode, StageInfo, StagedFile};

/// The helper's state folder: `$XDG_STATE_HOME/jarvis-app` when it is absolute (the XDG
/// spec ignores a relative one), else `<home>/.local/state/jarvis-app`; none without either.
#[must_use]
pub(crate) fn state_dir(xdg_state_home: Option<&OsStr>, home: Option<&Path>) -> Option<PathBuf> {
    let state = xdg_state_home
        .map(Path::new)
        .filter(|path| path.is_absolute())
        .map(Path::to_path_buf)
        .or_else(|| {
            home.filter(|home| home.is_absolute())
                .map(|home| home.join(".local").join("state"))
        })?;
    Some(state.join("jarvis-app"))
}

/// Whether `name` may be a folder or file name of a `stage`: `^[A-Za-z0-9._-]+$`, not `.`
/// or `..`.
#[must_use]
pub(super) fn is_stage_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Answers a `stage` frame: writes each file under `<state>/attachments/<folder>/`, in
/// order, replacing one already there, and gives their paths. Nothing is written unless
/// every name and every file's bytes are good.
///
/// # Errors
/// `refused` for a bad folder or file name, `protocol` for bytes that are not base64, `io`
/// when a write fails.
pub(crate) fn stage(
    state: &Path,
    folder: &str,
    files: &[StagedFile],
) -> Result<Vec<PathBuf>, Refusal> {
    if let Some(bad) = std::iter::once(folder)
        .chain(files.iter().map(|file| file.name.as_str()))
        .find(|name| !is_stage_name(name))
    {
        return Err(Refusal::new(
            HelperErrorCode::Refused,
            format!("{bad:?} is not a name of [A-Za-z0-9._-]"),
        ));
    }
    let decoded = files
        .iter()
        .map(|file| {
            STANDARD.decode(&file.base64).map_err(|error| {
                Refusal::new(
                    HelperErrorCode::Protocol,
                    format!("{:?} is not base64: {error}", file.name),
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let folder = state.join("attachments").join(folder);
    let io = |path: &Path, error: io::Error| {
        Refusal::new(HelperErrorCode::Io, format!("{}: {error}", path.display()))
    };
    // A link planted at the folder would take the files elsewhere: refused, never followed.
    if fs::symlink_metadata(&folder).is_ok_and(|meta| !meta.file_type().is_dir()) {
        let planted = io::Error::other("not a folder (a link is never followed)");
        return Err(io(&folder, planted));
    }
    fs::create_dir_all(&folder).map_err(|error| io(&folder, error))?;
    files
        .iter()
        .zip(decoded)
        .map(|(file, bytes)| {
            let path = folder.join(&file.name);
            replace(&path, &bytes).map_err(|error| io(&path, error))?;
            Ok(path)
        })
        .collect()
}

/// Answers a `stages` frame: each folder under `<state>/attachments`, in name order, with the
/// bytes of its files and its newest change. A link, a file, or a name that is not UTF-8 is
/// passed over; no stage folder is no folder.
#[must_use]
pub(crate) fn stages(state: &Path) -> Vec<StageInfo> {
    let Ok(entries) = fs::read_dir(state.join("attachments")) else {
        return Vec::new();
    };
    let mut stages: Vec<StageInfo> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let folder = entry.file_name().into_string().ok()?;
            let walked = walk(&entry.path(), None)?;
            let modified_ms = walked
                .modified
                .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |since| {
                    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
                });
            Some(StageInfo {
                folder,
                bytes: walked.bytes,
                modified_ms,
            })
        })
        .collect();
    stages.sort_by(|a, b| a.folder.cmp(&b.folder));
    stages
}

/// Answers an `unstage` frame: deletes `<state>/attachments/<folder>` and all in it (a link
/// inside is removed, never followed); the folder deleted, none when it was not there.
///
/// # Errors
/// `refused` for a name `stage` refuses or a folder that is a link (or no folder); `io` when
/// the delete fails.
pub(crate) fn unstage(state: &Path, folder: &str) -> Result<Vec<PathBuf>, Refusal> {
    if !is_stage_name(folder) {
        return Err(Refusal::new(
            HelperErrorCode::Refused,
            format!("{folder:?} is not a name of [A-Za-z0-9._-]"),
        ));
    }
    let path = state.join("attachments").join(folder);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(Refusal::new(
                HelperErrorCode::Io,
                format!("{}: {error}", path.display()),
            ));
        }
        Ok(meta) if !meta.file_type().is_dir() => {
            return Err(Refusal::new(
                HelperErrorCode::Refused,
                format!(
                    "{}: not a folder (a link is never followed)",
                    path.display()
                ),
            ));
        }
        Ok(_) => {}
    }
    fs::remove_dir_all(&path).map_err(|error| {
        Refusal::new(HelperErrorCode::Io, format!("{}: {error}", path.display()))
    })?;
    Ok(vec![path])
}

/// Writes `bytes` as a new file at `path`, removing what is there first (a link itself,
/// never its target). `create_new` refuses a link planted again in between, so a write
/// never goes through one.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(bytes)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::{is_stage_name, stage, stages, state_dir, unstage};
    use crate::host::protocol::{HelperErrorCode, StagedFile};

    #[test]
    fn the_state_dir_is_xdg_state_home_else_home_local_state() {
        // Absolute on this OS: `/srv` is not on Windows, which wants a drive.
        let root = std::env::temp_dir();
        let home = root.join("home").join("reviewer-a");
        let xdg = root.join("srv").join("state");
        assert_eq!(
            state_dir(Some(xdg.as_os_str()), Some(&home)),
            Some(xdg.join("jarvis-app"))
        );
        for unset in [None, Some(OsStr::new("")), Some(OsStr::new("relative"))] {
            assert_eq!(
                state_dir(unset, Some(&home)),
                Some(home.join(".local").join("state").join("jarvis-app"))
            );
        }
        assert_eq!(state_dir(None, None), None);
    }

    #[test]
    fn a_stage_name_is_one_plain_component() {
        for good in ["a.png", "acme-demo-7", "_x", "..a", "a..b"] {
            assert!(is_stage_name(good), "{good}");
        }
        for bad in ["", ".", "..", "a/b", "a b", "ä", "a\\b"] {
            assert!(!is_stage_name(bad), "{bad}");
        }
    }

    fn file(name: &str, base64: &str) -> StagedFile {
        StagedFile {
            name: name.to_owned(),
            base64: base64.to_owned(),
        }
    }

    #[test]
    fn stages_lists_each_folder_with_its_size() {
        let state = tempfile::tempdir().unwrap();
        assert!(stages(state.path()).is_empty(), "no stage folder yet");
        // "aGVsbG8=" is 5 bytes, "eHl6" 3.
        stage(
            state.path(),
            "qa-run-acme-demo-7-1",
            &[file("a.png", "aGVsbG8=")],
        )
        .unwrap();
        stage(
            state.path(),
            "plan-acme-demo-7",
            &[file("p.md", "eHl6"), file("q.md", "aGVsbG8=")],
        )
        .unwrap();
        std::fs::write(state.path().join("attachments").join("loose.txt"), b"x").unwrap();

        let listed = stages(state.path());
        let named: Vec<(&str, u64)> = listed
            .iter()
            .map(|info| (info.folder.as_str(), info.bytes))
            .collect();
        assert_eq!(
            named,
            [("plan-acme-demo-7", 8), ("qa-run-acme-demo-7-1", 5)]
        );
        assert!(listed.iter().all(|info| info.modified_ms > 0), "{listed:?}");
    }

    #[test]
    fn unstage_deletes_the_folder_and_a_missing_one_is_no_error() {
        let state = tempfile::tempdir().unwrap();
        let paths = stage(
            state.path(),
            "qa-run-acme-demo-7-1",
            &[file("a.png", "aGVsbG8=")],
        )
        .unwrap();
        let folder = paths[0].parent().unwrap().to_path_buf();
        assert_eq!(
            unstage(state.path(), "qa-run-acme-demo-7-1").unwrap(),
            std::slice::from_ref(&folder)
        );
        assert!(!folder.exists());
        assert_eq!(
            unstage(state.path(), "qa-run-acme-demo-7-1").unwrap(),
            Vec::<std::path::PathBuf>::new(),
            "nothing was there"
        );
    }

    #[test]
    fn unstage_refuses_a_name_outside_the_stage_folder() {
        let state = tempfile::tempdir().unwrap();
        let attachments = state.path().join("attachments");
        std::fs::create_dir_all(attachments.join("a").join("b")).unwrap();
        for bad in ["..", "a/b", "", "."] {
            let error = unstage(state.path(), bad).unwrap_err();
            assert_eq!(error.code, HelperErrorCode::Refused, "{bad:?}");
        }
        assert!(attachments.join("a").join("b").is_dir(), "nothing deleted");
        #[cfg(unix)]
        {
            let kept = state.path().join("kept");
            std::fs::create_dir(&kept).unwrap();
            std::fs::write(kept.join("x"), b"x").unwrap();
            std::os::unix::fs::symlink(&kept, attachments.join("linked")).unwrap();
            let error = unstage(state.path(), "linked").unwrap_err();
            assert_eq!(error.code, HelperErrorCode::Refused);
            assert!(kept.join("x").is_file(), "a link is never followed");
        }
    }
}
