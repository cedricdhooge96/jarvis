//! The shell's own choices, kept apart from the engine's store (Ruling I-2): `prefs.json` in the
//! app data folder, `{"notifications": true}`. The shell decides to notify while the window is
//! hidden, so the choice is the shell's; an engine setting would cost a protocol and a schema
//! change, and a remote tab has no shell and no bell. The engine reads only its own files in
//! that folder (`store.json`, its temp file, `assets/`), so this file is never its.
//!
//! Read once at start; a missing or unreadable file means every choice at its default (on).
//! Each change is written atomically: a temp file beside it, synced, then renamed over it.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

/// The file's name in the app data folder.
pub const PREFS_FILE: &str = "prefs.json";

/// Its temp file while a change is written: dot-led, so no other name in the folder is it.
const PREFS_TMP: &str = ".prefs.json.tmp";

/// The user's choices the shell keeps. A key the file lacks takes its default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    /// Whether a new Question raises an OS notification (spec item 10). On by default.
    pub notifications: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            notifications: true,
        }
    }
}

/// The choices in the file at `path`; the defaults when it is missing or does not read as
/// [`Prefs`] (logged at warn, so a hand-edited file that broke is seen).
#[must_use]
pub fn read(path: &Path) -> Prefs {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Prefs::default(),
        Err(error) => {
            log::warn!(
                "could not read {}: {error}; the defaults stand",
                path.display()
            );
            return Prefs::default();
        }
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        log::warn!(
            "{} does not read: {error}; the defaults stand",
            path.display()
        );
        Prefs::default()
    })
}

/// Writes `prefs` to `path` atomically: its folder made first, a temp file beside it written
/// and synced, then renamed over it, so a crash leaves the old file or the new one, never half;
/// then the folder synced, so the rename itself survives a power cut (as the engine's
/// `write_atomic`). A folder sync that fails is logged: the file is already the new one.
///
/// # Errors
///
/// Any I/O error up to the rename; the file at `path` is then as it was.
pub fn write(path: &Path, prefs: Prefs) -> io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    let tmp = dir.join(PREFS_TMP);
    let bytes = serde_json::to_vec_pretty(&prefs).map_err(io::Error::other)?;
    let written = fs::File::create(&tmp).and_then(|mut file| {
        file.write_all(&bytes)?;
        file.sync_all()
    });
    if let Err(error) = written.and_then(|()| fs::rename(&tmp, path)) {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    if let Err(error) = sync_folder(dir) {
        log::warn!("could not sync {} after a write: {error}", dir.display());
    }
    Ok(())
}

#[cfg(unix)]
fn sync_folder(dir: &Path) -> io::Result<()> {
    fs::File::open(dir)?.sync_all()
}

/// Windows cannot open a folder as a file, and its rename is already durable enough here.
#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "same signature as the Unix version"
)]
fn sync_folder(_dir: &Path) -> io::Result<()> {
    Ok(())
}

/// The choices in memory and the file they are kept in, managed in the app's state from
/// `setup`. A change reaches memory only once the file holds it.
#[derive(Debug)]
pub struct PrefsStore {
    path: PathBuf,
    /// The choices now, locked only to read or store them.
    current: Mutex<Prefs>,
    /// Held across a change's write, so changes land one at a time.
    writing: Mutex<()>,
}

impl PrefsStore {
    /// The store of the file at `path`, read now ([`read`]).
    #[must_use]
    pub fn open(path: PathBuf) -> Self {
        let current = Mutex::new(read(&path));
        Self {
            path,
            current,
            writing: Mutex::new(()),
        }
    }

    /// Whether a new Question raises an OS notification.
    #[must_use]
    pub fn notifications(&self) -> bool {
        self.lock().notifications
    }

    /// Turns notifications on or off, written first. The writer's lock is held across the
    /// write, so two changes land in the order they came; the choice itself is locked only to
    /// read it and to store the new one, so the notifier never waits on the file.
    ///
    /// # Errors
    ///
    /// The write's I/O error; the choice in memory is then unchanged.
    pub fn set_notifications(&self, on: bool) -> io::Result<()> {
        self.set_with(on, write)
    }

    fn set_with(
        &self,
        on: bool,
        write: impl FnOnce(&Path, Prefs) -> io::Result<()>,
    ) -> io::Result<()> {
        let _writer = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        // From the current choices, so a key added later keeps its value when this one changes.
        let mut next = *self.lock();
        next.notifications = on;
        write(&self.path, next)?;
        *self.lock() = next;
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Prefs> {
        // A panic while holding the lock leaves plain data behind; keep going.
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{PREFS_FILE, PREFS_TMP, Prefs, PrefsStore, read, write};

    /// The notifier reads the choice for each notice: a write in progress never holds it up.
    #[test]
    fn the_choice_reads_while_a_change_is_being_written() {
        let dir = tempfile::tempdir().unwrap();
        let store = PrefsStore::open(dir.path().join(PREFS_FILE));

        store
            .set_with(false, |path, prefs| {
                assert!(
                    store.current.try_lock().is_ok(),
                    "the choice is locked during the write"
                );
                write(path, prefs)
            })
            .unwrap();

        assert!(!store.notifications());
    }

    #[test]
    fn a_missing_file_means_notifications_on() {
        let dir = tempfile::tempdir().unwrap();

        assert_eq!(
            read(&dir.path().join(PREFS_FILE)),
            Prefs {
                notifications: true
            }
        );
    }

    #[test]
    fn a_file_that_is_not_json_means_notifications_on() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PREFS_FILE);
        fs::write(&path, "{\"notifications\": fal").unwrap();

        assert_eq!(
            read(&path),
            Prefs {
                notifications: true
            }
        );
    }

    #[test]
    fn a_choice_of_the_wrong_type_means_notifications_on() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PREFS_FILE);
        fs::write(&path, r#"{"notifications": "no"}"#).unwrap();

        assert_eq!(
            read(&path),
            Prefs {
                notifications: true
            }
        );
    }

    #[test]
    fn a_choice_written_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PREFS_FILE);

        write(
            &path,
            Prefs {
                notifications: false,
            },
        )
        .unwrap();

        assert_eq!(
            read(&path),
            Prefs {
                notifications: false
            }
        );
    }

    #[test]
    fn the_file_is_the_documented_shape() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PREFS_FILE);

        write(
            &path,
            Prefs {
                notifications: true,
            },
        )
        .unwrap();

        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json, serde_json::json!({ "notifications": true }));
    }

    #[test]
    fn a_write_makes_its_folder_and_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("dev.jarvis.hud");

        write(
            &folder.join(PREFS_FILE),
            Prefs {
                notifications: false,
            },
        )
        .unwrap();

        let names: Vec<_> = fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [PREFS_FILE]);
        assert!(!folder.join(PREFS_TMP).exists());
    }

    #[test]
    fn the_store_reads_the_file_at_open() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PREFS_FILE);
        write(
            &path,
            Prefs {
                notifications: false,
            },
        )
        .unwrap();

        assert!(!PrefsStore::open(path).notifications());
    }

    #[test]
    fn a_change_is_kept_in_memory_and_in_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PREFS_FILE);
        let store = PrefsStore::open(path.clone());

        store.set_notifications(false).unwrap();

        assert!(!store.notifications());
        assert!(!PrefsStore::open(path).notifications());
    }

    #[test]
    fn a_change_that_cannot_be_written_leaves_the_choice_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        // A file where the folder should be: the folder cannot be made.
        let blocker = dir.path().join("not-a-folder");
        fs::write(&blocker, "").unwrap();
        let store = PrefsStore::open(blocker.join(PREFS_FILE));

        assert!(store.set_notifications(false).is_err());
        assert!(store.notifications());
    }
}
