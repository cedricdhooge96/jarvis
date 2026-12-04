//! The archive (bounded resources, Task 5): `archive/archive.jsonl` in the data folder, beside
//! `store.json`, holds the work that ended and left the live state 30 days after its newest line
//! (`domain::archive`).
//!
//! One JSON object per line ([`append`]): `batch` and `report` (the batch and its
//! [`BatchReport`], derived when it moved; both `null` for loose Items) and `items`, each
//! `{id, item}` with the Item whole, as the store held it. A done batch is one line with all its
//! Items; the loose Items of one commit are one line. The line is written before the commit that
//! takes the work out of `store.json`, so a crash between the two leaves the work in both, never
//! in neither; the next Board commit archives it again (a line twice, never a line lost).
//!
//! The file rotates as the routing log does ([`routing_log`](super::routing_log)): an append that
//! would take it past [`ROTATE_AT`] first renames it to `archive.jsonl.1` (and `.1` to `.2` and so
//! on; the old `.5` is deleted), so the archive never holds more than [`KEEP_FILES`] older files
//! and the live one, and an empty file is never rotated. A rotation that fails is a `warn!` on
//! stderr and the line is appended to the live file all the same: no line is lost.
//!
//! The engine never reads the archive back and never sends it: no snapshot, frame or gateway
//! answer carries it. A crash can cut the last line short; the next append starts on a new line.
//! The engine owns the folder: the data folder's lock keeps a second engine off it.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::domain::batch_report::BatchReport;
use crate::domain::{Batch, Item, ItemId};

/// The archive's folder, in the data folder.
pub const ARCHIVE_DIR: &str = "archive";

/// The live file's name, in [`ARCHIVE_DIR`].
pub const ARCHIVE_FILE: &str = "archive.jsonl";

/// The size, in bytes, that an append may not take the live file past: the append rotates first.
pub const ROTATE_AT: u64 = 10 * 1024 * 1024;

/// How many rotated files stay (`archive.jsonl.1` to `.5`), beside the live one.
pub const KEEP_FILES: usize = 5;

/// One line.
#[derive(Serialize)]
struct Line<'a> {
    batch: Option<&'a Batch>,
    report: Option<&'a BatchReport>,
    items: Vec<ArchivedItem<'a>>,
}

#[derive(Serialize)]
struct ArchivedItem<'a> {
    id: &'a ItemId,
    item: &'a Item,
}

/// Appends one line to `archive/archive.jsonl` in `dir`: `batch` with its report (none for loose
/// Items) and `items`. The folder is made if it is not there. A write that would take the file
/// past [`ROTATE_AT`] rotates it first ([`KEEP_FILES`] older files stay).
///
/// # Errors
/// Any I/O error making the folder, opening, reading the last byte of, or writing the file, and
/// a line that does not serialize; the caller leaves the work in the state and goes on.
pub fn append(
    dir: &Path,
    batch: Option<(&Batch, &BatchReport)>,
    items: &[(ItemId, Item)],
) -> io::Result<()> {
    append_within(dir, batch, items, ROTATE_AT)
}

/// [`append`] with the limit `rotate_at` (the tests pass a small one).
fn append_within(
    dir: &Path,
    batch: Option<(&Batch, &BatchReport)>,
    items: &[(ItemId, Item)],
    rotate_at: u64,
) -> io::Result<()> {
    let entry = Line {
        batch: batch.map(|(batch, _)| batch),
        report: batch.map(|(_, report)| report),
        items: items
            .iter()
            .map(|(id, item)| ArchivedItem { id, item })
            .collect(),
    };
    let mut bytes = serde_json::to_vec(&entry).map_err(io::Error::from)?;
    bytes.push(b'\n');
    let folder = dir.join(ARCHIVE_DIR);
    std::fs::create_dir_all(&folder)?;
    let live = folder.join(ARCHIVE_FILE);
    let size = match std::fs::metadata(&live) {
        Ok(meta) => meta.len(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error),
    };
    // An empty file is never rotated: a line that alone passes the limit still lands whole.
    if size > 0
        && size.saturating_add(bytes.len() as u64) > rotate_at
        && let Err(error) = rotate(&folder)
    {
        tracing::warn!(
            file = %live.display(),
            %error,
            "the archive could not be rotated; the line is appended to the live file"
        );
    }
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(&live)?;
    if !ends_a_line(&mut file)? {
        bytes.insert(0, b'\n');
    }
    file.write_all(&bytes)
}

/// The name of rotated file `n` (`archive.jsonl.<n>`), in `folder`.
fn rotated(folder: &Path, n: usize) -> PathBuf {
    folder.join(format!("{ARCHIVE_FILE}.{n}"))
}

/// Renames the live file to `.1`, `.1` to `.2` and so on; the file that would become
/// `.<KEEP_FILES + 1>` is deleted first. A file that is not there is skipped.
fn rotate(folder: &Path) -> io::Result<()> {
    skip_missing(std::fs::remove_file(rotated(folder, KEEP_FILES)))?;
    for n in (1..KEEP_FILES).rev() {
        skip_missing(std::fs::rename(rotated(folder, n), rotated(folder, n + 1)))?;
    }
    skip_missing(std::fs::rename(
        folder.join(ARCHIVE_FILE),
        rotated(folder, 1),
    ))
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

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::domain::HudState;

    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn item(n: u32) -> (ItemId, Item) {
        let item = crate::domain::carry::examples::item("acme/demo", n, "done");
        (ItemId::new(format!("acme-demo-{n}")).unwrap(), item)
    }

    fn live_lines(dir: &Path) -> Vec<Value> {
        std::fs::read_to_string(dir.join(ARCHIVE_DIR).join(ARCHIVE_FILE))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// A done batch's line holds the batch, its report and its Items whole; a loose Item's line
    /// has no batch and no report.
    #[test]
    fn the_archive_line_holds_the_batch_report() {
        let mut state = HudState::default();
        let (id, row) = item(1);
        state.items.insert(id.clone(), row);
        let batch = crate::domain::examples::put_batch(&mut state).clone();
        let row = state.items[&id].clone();
        let report = crate::domain::batch_report::report(
            &state,
            &std::collections::BTreeMap::default(),
            &batch,
        );
        let dir = dir();

        append(dir.path(), Some((&batch, &report)), &[(id.clone(), row)]).unwrap();
        let (loose_id, loose) = item(2);
        append(dir.path(), None, &[(loose_id, loose)]).unwrap();

        let lines = live_lines(dir.path());
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["batch"]["id"], "run");
        assert_eq!(lines[0]["report"], serde_json::to_value(&report).unwrap());
        assert_eq!(lines[0]["report"]["batch"], "run");
        assert_eq!(lines[0]["items"][0]["id"], id.as_str());
        assert_eq!(lines[0]["items"][0]["item"]["n"], 1);
        assert_eq!(lines[1]["batch"], Value::Null);
        assert_eq!(lines[1]["report"], Value::Null);
        assert_eq!(lines[1]["items"][0]["item"]["n"], 2);
    }

    /// A line that would pass the limit rotates the file first, five older files stay, the sixth
    /// is deleted, the newest line is in the live file, and an empty file is never rotated.
    #[test]
    fn the_archive_rotates_and_keeps_five_files() {
        let dir = dir();
        let folder = dir.path().join(ARCHIVE_DIR);
        let (id, row) = item(1);
        let items = [(id, row)];
        let one = serde_json::to_vec(&Line {
            batch: None,
            report: None,
            items: vec![ArchivedItem {
                id: &items[0].0,
                item: &items[0].1,
            }],
        })
        .unwrap()
        .len() as u64
            + 1;
        // Room for one line: the second append rotates.
        let limit = one + one / 2;
        append_within(dir.path(), None, &items, 1).unwrap();
        assert!(
            !rotated(&folder, 1).exists(),
            "an empty file is never rotated"
        );
        for round in 0..8 {
            let (id, mut row) = item(1);
            row.title = format!("round {round}");
            append_within(dir.path(), None, &[(id, row)], limit).unwrap();
        }
        for n in 1..=KEEP_FILES {
            assert!(rotated(&folder, n).exists(), "file {n}");
        }
        assert!(!rotated(&folder, KEEP_FILES + 1).exists(), "no sixth file");
        let title_of = |path: &Path| -> String {
            let text = std::fs::read_to_string(path).unwrap();
            let line: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
            line["items"][0]["item"]["title"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert_eq!(title_of(&folder.join(ARCHIVE_FILE)), "round 7");
        assert_eq!(title_of(&rotated(&folder, 1)), "round 6");
        assert_eq!(title_of(&rotated(&folder, KEEP_FILES)), "round 2");
    }

    /// A rotation that fails loses no line: the line goes to the live file.
    #[test]
    fn a_failed_rotation_still_appends() {
        let dir = dir();
        let folder = dir.path().join(ARCHIVE_DIR);
        let (id, row) = item(1);
        let items = [(id, row)];
        append_within(dir.path(), None, &items, 1).unwrap();
        // A folder where the oldest rotated file belongs: deleting it as a file fails.
        std::fs::create_dir_all(rotated(&folder, KEEP_FILES).join("inside")).unwrap();
        append_within(dir.path(), None, &items, 1).unwrap();
        assert_eq!(
            live_lines(dir.path()).len(),
            2,
            "both lines are in the live file"
        );
    }

    /// A cut last line never fuses with the next one.
    #[test]
    fn a_cut_line_does_not_fuse_with_the_next() {
        let dir = dir();
        let folder = dir.path().join(ARCHIVE_DIR);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(ARCHIVE_FILE), b"{\"batch\":").unwrap();
        let (id, row) = item(1);
        append(dir.path(), None, &[(id, row)]).unwrap();
        let text = std::fs::read_to_string(folder.join(ARCHIVE_FILE)).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(serde_json::from_str::<Value>(lines[1]).is_ok());
    }
}
