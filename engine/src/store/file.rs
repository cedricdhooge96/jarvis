//! The store's files: the one commit sequence (atomic writes), and the one read of
//! `store.json`'s bytes (`decode`).
//!
//! A write goes to a temp file next to its target, is flushed to disk, is renamed over
//! the target, and (on Unix) the folder is flushed, so a crash leaves the old file or the
//! new one, never half of either.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde_json::Value;

/// How often a rename is retried on Windows, and how long to wait between tries.
#[cfg(windows)]
const RENAME_TRIES: u32 = 10;
#[cfg(windows)]
const RENAME_PAUSE: std::time::Duration = std::time::Duration::from_millis(50);

/// How a write that reached the rename ended.
#[derive(Debug)]
#[must_use]
pub(crate) enum Written {
    /// The file is replaced and its folder is flushed.
    Durable,
    /// The file is replaced, but flushing the folder failed: the new bytes are what the
    /// file holds, only their survival of a power cut is in doubt.
    FolderSyncFailed(io::Error),
}

/// Replaces `target` with `bytes` through the temp file `tmp`, which must sit in the same folder.
///
/// # Errors
/// Any I/O error up to and including the rename; the target is then still the old file. The
/// temp file may remain and is removed by [`remove_stale`] at the next start. A failure
/// after the rename is not an error: the target already is the new file, so it is returned
/// as [`Written::FolderSyncFailed`].
pub(crate) fn write_atomic(target: &Path, tmp: &Path, bytes: &[u8]) -> io::Result<Written> {
    write_atomic_with(target, tmp, bytes, sync_parent)
}

fn write_atomic_with(
    target: &Path,
    tmp: &Path,
    bytes: &[u8],
    sync_folder: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<Written> {
    let mut file = File::create(tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    rename_over(tmp, target)?;
    Ok(match sync_folder(target) {
        Ok(()) => Written::Durable,
        Err(error) => Written::FolderSyncFailed(error),
    })
}

/// Removes `path` when it exists; a missing file is not an error.
///
/// # Errors
/// Any I/O error other than the file being absent.
pub(crate) fn remove_stale(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Removes every `.<name>.tmp` file in `dir`: what an interrupted asset write leaves.
/// An asset id never starts with a dot, so these names are never an asset.
///
/// # Errors
/// Any I/O error other than the folder being absent.
pub(crate) fn remove_stale_asset_tmps(dir: &Path) -> io::Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let path = entry?.path();
        let stale = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with('.') && name.strip_suffix(".tmp").is_some());
        if stale {
            remove_stale(&path)?;
        }
    }
    Ok(())
}

/// The temp file of an asset: dot-prefixed, so it cannot collide with an asset id.
#[must_use]
pub(crate) fn asset_tmp(assets_dir: &Path, id: &str) -> PathBuf {
    assets_dir.join(format!(".{id}.tmp"))
}

/// What the bytes of a store file hold.
#[derive(Debug)]
pub(crate) enum Decoded<T> {
    /// A file of the current schema, read in one typed pass.
    Current(T),
    /// Any other file: another schema, or one the typed read refused. Its JSON, for the
    /// caller to migrate or to explain, and why the typed read did not take it.
    Other {
        /// The file's JSON.
        value: Value,
        /// The typed read's error; none when it read a file of another schema.
        typed: Option<String>,
    },
}

/// Decodes a store file's `bytes` as `T` in one typed pass, when `current` says that is the
/// schema it reads (Ruling T12: a current-schema store is parsed once, with no `Value` of it
/// first). Only a file the typed read refuses, or one of another schema, is read again, as a
/// `Value`: an older schema's migration edits one.
///
/// # Errors
/// The bytes are no JSON: the `Value` read's error.
pub(crate) fn decode<T: DeserializeOwned>(
    bytes: &[u8],
    current: impl Fn(&T) -> bool,
) -> Result<Decoded<T>, String> {
    let typed = match serde_json::from_slice::<T>(bytes) {
        Ok(data) if current(&data) => return Ok(Decoded::Current(data)),
        Ok(_) => None,
        Err(error) => Some(error.to_string()),
    };
    let value = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    Ok(Decoded::Other { value, typed })
}

#[cfg(not(windows))]
fn rename_over(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

/// An antivirus or an indexer can hold the target for a moment, so a sharing violation
/// (32) or an access-denied (5) is retried.
#[cfg(windows)]
fn rename_over(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 1;
    loop {
        match fs::rename(from, to) {
            Err(error) if tries < RENAME_TRIES && matches!(error.raw_os_error(), Some(5 | 32)) => {
                tries += 1;
                std::thread::sleep(RENAME_PAUSE);
            }
            outcome => return outcome,
        }
    }
}

#[cfg(unix)]
pub(super) fn sync_parent(target: &Path) -> io::Result<()> {
    match target.parent() {
        Some(parent) => File::open(parent)?.sync_all(),
        None => Ok(()),
    }
}

/// Windows cannot open a folder as a file, and its rename is already durable enough here.
#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "same signature as the Unix version"
)]
pub(super) fn sync_parent(_target: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;

    use super::{
        Written, asset_tmp, remove_stale, remove_stale_asset_tmps, write_atomic, write_atomic_with,
    };

    #[test]
    fn write_atomic_replaces_the_target_and_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("store.json");
        let tmp = dir.path().join("store.json.tmp");
        fs::write(&target, b"old").unwrap();
        assert!(matches!(
            write_atomic(&target, &tmp, b"new").unwrap(),
            Written::Durable
        ));
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert!(!tmp.exists());
    }

    #[test]
    fn a_folder_sync_failure_after_the_rename_is_reported_not_raised() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("store.json");
        let tmp = dir.path().join("store.json.tmp");
        fs::write(&target, b"old").unwrap();
        let written =
            write_atomic_with(&target, &tmp, b"new", |_| Err(io::Error::other("sync"))).unwrap();
        assert!(matches!(written, Written::FolderSyncFailed(_)));
        assert_eq!(
            fs::read(&target).unwrap(),
            b"new",
            "the rename had happened"
        );
    }

    #[test]
    fn write_atomic_creates_a_missing_target() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("a");
        let tmp = dir.path().join(".a.tmp");
        assert!(matches!(
            write_atomic(&target, &tmp, b"x").unwrap(),
            Written::Durable
        ));
        assert_eq!(fs::read(&target).unwrap(), b"x");
    }

    #[test]
    fn remove_stale_ignores_a_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        remove_stale(&dir.path().join("none")).unwrap();
    }

    #[test]
    fn stale_asset_temp_files_go_and_assets_stay() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(asset_tmp(dir.path(), "a1"), b"half").unwrap();
        fs::write(dir.path().join("a1.tmp"), b"an asset whose id ends in .tmp").unwrap();
        remove_stale_asset_tmps(dir.path()).unwrap();
        assert!(!asset_tmp(dir.path(), "a1").exists());
        assert!(dir.path().join("a1.tmp").exists());
    }

    #[test]
    fn stale_asset_cleanup_ignores_a_missing_folder() {
        let dir = tempfile::tempdir().unwrap();
        remove_stale_asset_tmps(&dir.path().join("assets")).unwrap();
    }
}
