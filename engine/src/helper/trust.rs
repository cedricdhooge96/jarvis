//! The `trust` frame (D4, spec Section 5): a clone's trust key in the host's `.claude.json`.
//!
//! Claim 2 (2026-11-03): the file is `<home>/.claude.json` for the default config folder and
//! `$CLAUDE_CONFIG_DIR/.claude.json` when that variable is set; Claude Code writes it whole,
//! by rename. The helper writes it the same way: read, merge the one key
//! ([`with_trust`]), write a temporary file in the same folder with the original's mode,
//! fsync, rename over the original, then read it again and check the key, at most
//! [`TRIES`] times. A file that is not JSON is left as it is.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;

use super::exec::Refusal;
use crate::domain::trust::{is_trusted, trust_key, with_trust};
use crate::host::protocol::HelperErrorCode;

/// How many times a write is tried before the frame answers `io`.
const TRIES: usize = 3;

/// The settings file's name, in the config folder or the home folder.
const SETTINGS: &str = ".claude.json";

/// Numbers this helper's temporary files, so two writes at once never share one.
static TEMP: AtomicU64 = AtomicU64::new(0);

/// Where `claude` keeps the settings that hold the trust keys: `<config_dir_var>/.claude.json`
/// when `$CLAUDE_CONFIG_DIR` is set (`config_dir_var`), else `<home>/.claude.json`, beside
/// the default config folder `<home>/.claude`, never inside it (claim 2).
#[must_use]
pub(crate) fn settings_path(config_dir_var: Option<&Path>, home: &Path) -> PathBuf {
    config_dir_var.unwrap_or(home).join(SETTINGS)
}

/// Answers a `trust` frame: whether the clone at `path` is trusted in `settings`, after
/// writing its key when `set`.
///
/// # Errors
/// `refused` when `path` is not one of the last scan's `clones` (canonical paths); `io` when
/// the file cannot be read, is not JSON, cannot be written, or does not hold the key after
/// [`TRIES`] writes.
pub(crate) fn trust(
    path: &Path,
    set: bool,
    clones: &[PathBuf],
    settings: &Path,
) -> Result<bool, Refusal> {
    let clone = path
        .canonicalize()
        .ok()
        .filter(|real| clones.contains(real))
        .ok_or_else(|| {
            Refusal::new(
                HelperErrorCode::Refused,
                format!("{} is not a scanned clone", path.display()),
            )
        })?;
    let key = trust_key(&clone);
    if !set {
        return Ok(is_trusted(&read_settings(settings)?, &key));
    }
    for attempt in 1..=TRIES {
        let merged = with_trust(read_settings(settings)?, &key);
        write_whole(settings, &merged).map_err(|error| io_refusal(settings, &error))?;
        if is_trusted(&read_settings(settings)?, &key) {
            return Ok(true);
        }
        // A session wrote its own copy between the rename and the read: write again.
        tracing::debug!(attempt, "the trust key did not hold");
    }
    Err(Refusal::new(
        HelperErrorCode::Io,
        format!(
            "the trust key did not hold in {} after {TRIES} writes",
            settings.display()
        ),
    ))
}

/// The settings as JSON: an empty object when the file is absent.
fn read_settings(settings: &Path) -> Result<Value, Refusal> {
    let text = match fs::read(settings) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Value::Object(serde_json::Map::new()));
        }
        Err(error) => return Err(io_refusal(settings, &error)),
    };
    serde_json::from_slice(&text).map_err(|error| {
        Refusal::new(
            HelperErrorCode::Io,
            format!(
                "{} is not JSON ({error}); it is left as it is",
                settings.display()
            ),
        )
    })
}

fn io_refusal(settings: &Path, error: &io::Error) -> Refusal {
    Refusal::new(
        HelperErrorCode::Io,
        format!("{}: {error}", settings.display()),
    )
}

/// Writes `value` over `settings` whole: a temporary file in the same folder, with the
/// original's mode (`0600` for a new file), fsynced, then renamed over it.
fn write_whole(settings: &Path, value: &Value) -> io::Result<()> {
    let folder = settings
        .parent()
        .ok_or_else(|| io::Error::other("the settings file has no folder"))?;
    let temp = folder.join(format!(
        "{SETTINGS}.jarvis-{}-{}.tmp",
        std::process::id(),
        TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let mut text = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    text.push(b'\n');
    let written = write_synced(&temp, settings, &text).and_then(|()| fs::rename(&temp, settings));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written?;
    // The rename itself is durable once the folder is synced; a folder that cannot be
    // opened or synced (some file systems) leaves the rename done all the same.
    if let Ok(folder) = File::open(folder) {
        let _ = folder.sync_all();
    }
    Ok(())
}

/// Writes `text` to a new `temp` with the mode of `like`, and fsyncs it.
fn write_synced(temp: &Path, like: &Path, text: &[u8]) -> io::Result<()> {
    let mut file = create(temp, like)?;
    file.write_all(text)?;
    file.sync_all()
}

/// The temporary file, with the mode of `like` (or `0600`): the file holds the user's
/// login details, so it is never readable by others when the original is not.
#[cfg(unix)]
fn create(temp: &Path, like: &Path) -> io::Result<File> {
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
    let mode = fs::metadata(like).map_or(0o600, |meta| meta.permissions().mode() & 0o7777);
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(mode)
        .open(temp)?;
    // The umask may have taken bits off the mode asked for.
    file.set_permissions(fs::Permissions::from_mode(mode))?;
    Ok(file)
}

/// The temporary file (a Windows host is phase 4: its mode is the folder's default).
#[cfg(not(unix))]
fn create(temp: &Path, _like: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(temp)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;

    use super::{settings_path, trust};
    use crate::host::protocol::HelperErrorCode;

    #[test]
    fn settings_path_is_beside_the_default_config_and_inside_a_set_one() {
        let home = Path::new("/home/reviewer-a");
        assert_eq!(
            settings_path(None, home),
            Path::new("/home/reviewer-a/.claude.json")
        );
        assert_eq!(
            settings_path(Some(Path::new("/srv/acme/claude")), home),
            Path::new("/srv/acme/claude/.claude.json")
        );
        // A set variable that names the default folder is still a set one: claude keeps the
        // file inside it then.
        assert_eq!(
            settings_path(Some(Path::new("/home/reviewer-a/.claude")), home),
            Path::new("/home/reviewer-a/.claude/.claude.json")
        );
    }

    #[test]
    fn a_settings_file_that_is_not_json_is_left_as_it_is() {
        let temp = tempfile::tempdir().unwrap();
        let clone = temp.path().join("acme-demo");
        std::fs::create_dir_all(&clone).unwrap();
        let real = clone.canonicalize().unwrap();
        let settings = temp.path().join(".claude.json");
        std::fs::write(&settings, "{ half").unwrap();
        let refusal = trust(&clone, true, std::slice::from_ref(&real), &settings).unwrap_err();
        assert_eq!(refusal.code, HelperErrorCode::Io);
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), "{ half");
    }

    #[test]
    fn a_missing_settings_file_reads_untrusted_and_is_made_on_a_write() {
        let temp = tempfile::tempdir().unwrap();
        let clone = temp.path().join("acme-demo");
        std::fs::create_dir_all(&clone).unwrap();
        let real = clone.canonicalize().unwrap();
        let settings = temp.path().join(".claude.json");
        let clones = std::slice::from_ref(&real);
        assert_eq!(trust(&clone, false, clones, &settings), Ok(false));
        assert!(!settings.exists());
        assert_eq!(trust(&clone, true, clones, &settings), Ok(true));
        let written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
        assert_eq!(
            written,
            json!({"projects": {real.to_str().unwrap(): {"hasTrustDialogAccepted": true}}})
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&settings).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }
}
