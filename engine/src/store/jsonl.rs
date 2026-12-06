//! The one rotating append of the store's JSON-line logs (bounded resources, Tasks 4 and 5):
//! `routing.jsonl` ([`routing_log`](super::routing_log)) and `archive/archive.jsonl`
//! ([`archive`](super::archive)).
//!
//! [`append_rotating`] adds bytes to the live file, `<name>`, in a folder. An append that would
//! take the live file past [`Limits::rotate_at`] first renames it to `<name>.1` (and `.1` to `.2`
//! and so on); the file that would become `.<keep + 1>` is deleted, so a log never holds more
//! than [`Limits::keep`] older files and the live one. An empty file is never rotated: a write
//! that alone passes the limit still lands whole. A rotation that fails is a `warn!` on stderr
//! and the bytes are appended to the live file all the same: no line is lost (ruling R10 of
//! bounded resources). A crash can cut the last line short: the append starts on a new line, so
//! a cut line never fuses with the next one.
//!
//! The file is made durable only when [`Limits::durable`] is set: the bytes are flushed to disk
//! (`sync_data`), and, when the append made the file or rotated it, the folder too. The archive
//! sets it, as its line must be on disk before the commit that takes the work out of
//! `store.json`; the routing log does not, as it is a log.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use super::file;

/// How a log rotates and how far it is made durable.
#[derive(Debug, Clone, Copy)]
pub(super) struct Limits {
    /// The size, in bytes, that an append may not take the live file past: it rotates first.
    pub rotate_at: u64,
    /// How many rotated files stay beside the live one.
    pub keep: usize,
    /// Whether the append is flushed to disk before it returns.
    pub durable: bool,
}

/// Appends `bytes` (whole lines, each ending in a newline) to `folder`'s file `name` (see the
/// module head). The folder must exist.
///
/// # Errors
/// Any I/O error opening, reading the last byte of, writing or flushing the live file; a
/// rotation that fails is not one.
pub(super) fn append_rotating(
    folder: &Path,
    name: &str,
    mut bytes: Vec<u8>,
    limits: Limits,
) -> io::Result<()> {
    let live = folder.join(name);
    let size = match std::fs::metadata(&live) {
        Ok(meta) => meta.len(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error),
    };
    // A new file or a rotation changes the folder's entries: a durable append flushes them.
    let mut entries_changed = size == 0;
    if size > 0 && size.saturating_add(bytes.len() as u64) > limits.rotate_at {
        match rotate(folder, name, limits.keep) {
            Ok(()) => entries_changed = true,
            Err(error) => {
                tracing::warn!(
                    file = %live.display(),
                    %error,
                    "the log could not be rotated; the line is appended to the live file"
                );
            }
        }
    }
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(&live)?;
    if !ends_a_line(&mut file)? {
        bytes.insert(0, b'\n');
    }
    file.write_all(&bytes)?;
    if limits.durable {
        file.sync_data()?;
        if entries_changed {
            file::sync_parent(&live)?;
        }
    }
    Ok(())
}

/// The name of rotated file `n` (`<name>.<n>`), in `folder`.
fn rotated(folder: &Path, name: &str, n: usize) -> PathBuf {
    folder.join(format!("{name}.{n}"))
}

/// Renames the live file to `.1`, `.1` to `.2` and so on; the file that would become
/// `.<keep + 1>` is deleted first. A file that is not there is skipped.
fn rotate(folder: &Path, name: &str, keep: usize) -> io::Result<()> {
    skip_missing(std::fs::remove_file(rotated(folder, name, keep)))?;
    for n in (1..keep).rev() {
        skip_missing(std::fs::rename(
            rotated(folder, name, n),
            rotated(folder, name, n + 1),
        ))?;
    }
    skip_missing(std::fs::rename(folder.join(name), rotated(folder, name, 1)))
}

/// `result`, except that a missing file is no error.
fn skip_missing(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Whether `file` is empty or its last byte ends a line: else a crash cut its last line short.
fn ends_a_line(file: &mut File) -> io::Result<bool> {
    if file.metadata()?.len() == 0 {
        return Ok(true);
    }
    file.seek(SeekFrom::End(-1))?;
    let mut last = [0_u8];
    file.read_exact(&mut last)?;
    Ok(last[0] == b'\n')
}
