//! The `transcript` frame: the tail of a session's transcript, parsed on the host
//! (`domain::transcript`), so the controller is sent what it decides by, never the file. And
//! the `purge` frame ([`Transcripts::purge`], spec §5.6, fact F13): the transcript `claude rm`
//! keeps, deleted by the same path rule ([`slug_folder`]).
//!
//! The file is `<config>/projects/<slug(cwd)>/<sessionId>.jsonl` (the slug: every character
//! outside `[A-Za-z0-9]` becomes `-`, as the real tool's folders show), else the first
//! `<config>/projects/*/<sessionId>.jsonl` (a worktree session's file may sit under another
//! folder's slug). Per sessionId the helper keeps, in memory only, the file, the byte offset
//! it read to and the parse so far, and reads only what came after: a file that shrank is
//! read again from its start.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{ErrorKind, Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

use super::exec::Refusal;
use crate::domain::agents::is_claude_id;
use crate::domain::transcript::{TranscriptState, TranscriptTail};
use crate::host::protocol::HelperErrorCode;

/// The folder name the real tool gives a session started in `cwd`.
#[must_use]
fn slug(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// The folder the real tool keeps the transcripts of the sessions started in `cwd` in:
/// `<config>/projects/<slug(cwd)>`.
fn slug_folder(config: &Path, cwd: &Path) -> PathBuf {
    config.join("projects").join(slug(cwd))
}

/// One transcript file as far as it was read.
#[derive(Debug)]
struct Read {
    path: PathBuf,
    offset: u64,
    state: TranscriptState,
}

impl Read {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            offset: 0,
            state: TranscriptState::default(),
        }
    }
}

/// One session's transcript as far as it was read, and its subagents' files (issue #96).
#[derive(Debug)]
struct Session {
    main: Read,
    subagents: HashMap<PathBuf, Read>,
}

/// The transcripts this helper read, by sessionId.
#[derive(Debug, Default)]
pub(crate) struct Transcripts {
    read: HashMap<String, Session>,
}

impl Transcripts {
    /// Answers a `transcript` frame for `session_id`, started in `cwd`, under `config`, the
    /// helper's `claude` config folder: `found: false` when no file holds it. Its tokens count
    /// the messages written after `since` (`TranscriptState::tail`).
    ///
    /// # Errors
    /// `refused` when `session_id` is no `claude` id (it names a file).
    pub(crate) fn tail(
        &mut self,
        config: Option<&Path>,
        session_id: &str,
        cwd: &Path,
        since: Option<&str>,
    ) -> Result<TranscriptTail, Refusal> {
        if !is_claude_id(session_id) {
            return Err(Refusal::new(
                HelperErrorCode::Refused,
                format!("{session_id:?} is not a session id"),
            ));
        }
        let known = self
            .read
            .get(session_id)
            .map(|session| session.main.path.clone())
            .filter(|path| path.is_file());
        let Some(path) = known.or_else(|| config.and_then(|config| find(config, session_id, cwd)))
        else {
            return Ok(TranscriptTail::default());
        };
        let session = self
            .read
            .entry(session_id.to_owned())
            .or_insert_with(|| Session {
                main: Read::new(path.clone()),
                subagents: HashMap::new(),
            });
        if session.main.path != path {
            *session = Session {
                main: Read::new(path),
                subagents: HashMap::new(),
            };
        }
        match more(&mut session.main) {
            Ok(()) => {
                let mut tail = session.main.state.tail(since);
                for file in subagent_files(&session.main.path) {
                    let read = session
                        .subagents
                        .entry(file.clone())
                        .or_insert_with(|| Read::new(file));
                    // A subagent's file that does not read counts nothing now: it reads next time.
                    if more(read).is_ok() {
                        tail.add_subagent(&read.state.tail(since));
                    }
                }
                Ok(tail)
            }
            Err(error) => {
                // The file went between the look and the read: none, until it is there.
                tracing::debug!(session_id, %error, "the transcript did not read");
                self.read.remove(session_id);
                Ok(TranscriptTail::default())
            }
        }
    }
}

impl Transcripts {
    /// Answers a `purge` frame for `session_id`, started in `cwd`, under `config`, the
    /// helper's `claude` config folder: deletes only `<sessionId>.jsonl` and the session's own
    /// folder `<sessionId>/` in [`slug_folder`] (no other folder's: a file found elsewhere is
    /// another `cwd`'s), then that folder when it is left empty; what was deleted, none when
    /// nothing was there. A slug folder that is a link, not a real folder, is not followed:
    /// nothing is deleted. The session's read is forgotten.
    ///
    /// # Errors
    /// `refused` when `session_id` is no `claude` id (it names a file) or `cwd` is not
    /// absolute (its slug would name no session's folder); `io` when a delete fails.
    pub(crate) fn purge(
        &mut self,
        config: Option<&Path>,
        session_id: &str,
        cwd: &Path,
    ) -> Result<Vec<PathBuf>, Refusal> {
        if !is_claude_id(session_id) {
            return Err(Refusal::new(
                HelperErrorCode::Refused,
                format!("{session_id:?} is not a session id"),
            ));
        }
        if !cwd.is_absolute() {
            return Err(Refusal::new(
                HelperErrorCode::Refused,
                format!("{} is not an absolute folder", cwd.display()),
            ));
        }
        self.read.remove(session_id);
        let Some(config) = config else {
            return Ok(Vec::new());
        };
        let folder = slug_folder(config, cwd);
        let failed = |path: &Path, error: std::io::Error| {
            Refusal::new(
                HelperErrorCode::Io,
                format!("{} was not deleted: {error}", path.display()),
            )
        };
        // A real folder only: a slug folder that is a link (or not there) is not followed, and
        // nothing is deleted.
        if !fs::symlink_metadata(&folder).is_ok_and(|meta| meta.is_dir()) {
            tracing::debug!(session_id, "no real slug folder: nothing purged");
            return Ok(Vec::new());
        }
        let mut removed = Vec::new();
        let file = folder.join(format!("{session_id}.jsonl"));
        match fs::remove_file(&file) {
            Ok(()) => removed.push(file),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(failed(&file, error)),
        }
        // A real folder only: a link is not followed out of the slug folder.
        let own = folder.join(session_id);
        if fs::symlink_metadata(&own).is_ok_and(|meta| meta.is_dir()) {
            fs::remove_dir_all(&own).map_err(|error| failed(&own, error))?;
            removed.push(own);
        }
        if fs::remove_dir(&folder).is_ok() {
            removed.push(folder);
        }
        tracing::debug!(session_id, removed = removed.len(), "session log purged");
        Ok(removed)
    }
}

/// The files of the subagents the session of `main` ran: `<sessionId>/subagents/agent-*.jsonl`
/// beside its file (issue #96), in name order.
fn subagent_files(main: &Path) -> Vec<PathBuf> {
    let folder = main.with_extension("").join("subagents");
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl") && path.is_file())
        .collect();
    files.sort();
    files
}

/// Reads what `read`'s file holds past its offset into its parse.
fn more(read: &mut Read) -> std::io::Result<()> {
    let mut file = File::open(&read.path)?;
    let size = file.metadata()?.len();
    if size < read.offset {
        tracing::debug!(path = %read.path.display(), "the transcript shrank: read again");
        read.offset = 0;
        read.state = TranscriptState::default();
    }
    let from = read.offset;
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    read.state.feed(&bytes);
    read.offset = from + u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    tracing::debug!(path = %read.path.display(), from, bytes = bytes.len(), "transcript read");
    Ok(())
}

/// The transcript file of `session_id`: under the slug of `cwd` first, then in any project
/// folder.
fn find(config: &Path, session_id: &str, cwd: &Path) -> Option<PathBuf> {
    let projects = config.join("projects");
    let name = format!("{session_id}.jsonl");
    let first = slug_folder(config, cwd).join(&name);
    if first.is_file() {
        return Some(first);
    }
    let mut folders: Vec<PathBuf> = fs::read_dir(&projects)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    folders.sort();
    folders
        .into_iter()
        .map(|folder| folder.join(&name))
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::slug;

    #[test]
    fn the_slug_turns_every_character_outside_letters_and_digits_into_a_dash() {
        assert_eq!(
            slug(Path::new(
                "/home/a.b/repos/acme_demo/.claude/worktrees/gh-17"
            )),
            "-home-a-b-repos-acme-demo--claude-worktrees-gh-17"
        );
    }
}
