//! The `stage` frame: attachment bytes written under
//! `<state dir>/attachments/<folder>/<name>`, for a Worker's prompt to name (spec Section 8).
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
use crate::host::protocol::{HelperErrorCode, StagedFile};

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
fn is_stage_name(name: &str) -> bool {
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

    use super::{is_stage_name, state_dir};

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
}
