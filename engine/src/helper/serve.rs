//! One `serve` call (D19): a dev server, any program the Setup's `command` names, run with
//! no shell in a clone of the last scan, found and run on the command `PATH` as a `command`'s
//! program is (Ruling R22). It is answered `started {pid}` once it runs and
//! `exit` when it ends, with the last [`TAIL_BYTES`] of its stderr; its output is not
//! streamed (stdout goes nowhere). It runs in its own process group as an `exec` call does,
//! and `cancel` and the helper's exit stop it the same way (TERM, the grace, KILL): the
//! server dies with the helper, so with the app (I8), while a Worker outlives both.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt as _};
use tokio::process::{Child, Command};
use tokio::sync::oneshot;

use super::command;
use super::exec::{Group, Refusal, Tail, exit_frame, inside_a_clone, stop_call};
use crate::host::protocol::{HelperErrorCode, HelperReply};

/// The bytes of stderr the `exit` frame carries at most: the last ones.
const TAIL_BYTES: usize = 64 * 1024;

/// How long the stderr pipe is read after the server ended: a process that left its group
/// may hold the pipe open for good.
const STDERR_DRAIN: Duration = Duration::from_secs(1);

/// A started server: its group, for `cancel` and the helper's exit, its pid, and the child to
/// [`run`].
#[derive(Debug)]
pub(crate) struct Served {
    /// The server's process group.
    pub group: Arc<Group>,
    /// Its pid, which the `started` frame carries.
    pub pid: u32,
    child: Child,
}

/// Starts `argv` in `cwd` (canonical, inside one of the real `clones`): `argv[0]` found as a
/// `command`'s is (`command::program_of`: on the command `PATH`, `path_var`, without the
/// `/mnt` folders when `in_wsl`; or, when it is a relative path, under `cwd`), and run with that
/// `PATH` (Ruling R22: nvm's `npm run dev`); no tool mapping and no shell.
///
/// # Errors
/// A [`Refusal`]: `refused` for an empty `argv` or a `cwd` outside the clones, `not_found`
/// for a first word that is no program (`<program> not found on this machine's PATH`), `io`
/// for any other spawn failure.
pub(crate) fn start(
    argv: &[String],
    cwd: &Path,
    clones: &[PathBuf],
    path_var: &OsStr,
    in_wsl: bool,
) -> Result<Served, Refusal> {
    let Some(program) = argv.first() else {
        return Err(Refusal::new(
            HelperErrorCode::Refused,
            "argv is empty".to_owned(),
        ));
    };
    let outside = || {
        Refusal::new(
            HelperErrorCode::Refused,
            format!("{} is not in a scanned clone", cwd.display()),
        )
    };
    let cwd = cwd.canonicalize().map_err(|_| outside())?;
    if !inside_a_clone(&cwd, clones) {
        return Err(outside());
    }
    // A path (`./node_modules/.bin/vite`) is the clone's, joined on there: how a relative
    // program with `current_dir` resolves differs by OS. A bare name is looked up on `PATH`.
    // `../x` may leave the clone: accepted, the command is the user's own Setup's, and an
    // absolute path or a `PATH` name runs anything already (Task 15 re-review).
    let resolved = command::program_of(program, &cwd, path_var, in_wsl)
        .map_err(|reason| Refusal::new(HelperErrorCode::NotFound, reason))?;
    let mut command = Command::new(&resolved);
    command
        .args(argv.iter().skip(1))
        .current_dir(command::start_dir(&cwd))
        .env("PATH", command::child_path(path_var, in_wsl))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        // A backstop: the group kill is what takes the grandchildren too.
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let child = command.spawn().map_err(|error| match error.kind() {
        // Gone between the lookup and the spawn.
        io::ErrorKind::NotFound => Refusal::new(
            HelperErrorCode::NotFound,
            format!("{program} not found at {}", resolved.display()),
        ),
        _ => Refusal::new(
            HelperErrorCode::Io,
            format!("the server did not start: {error}"),
        ),
    })?;
    let pid = child
        .id()
        .ok_or_else(|| Refusal::new(HelperErrorCode::Io, "the server has no pid".to_owned()))?;
    let group = Group::of(&child)
        .map_err(|error| Refusal::new(HelperErrorCode::Io, format!("no process group: {error}")))?;
    Ok(Served {
        group: Arc::new(group),
        pid,
        child,
    })
}

/// Runs a started server to its end, or until `stop` fires (or its sender is dropped): then
/// TERM, `grace`, KILL to its group. Whatever it left in its group is killed. Its `exit`
/// frame, with the last [`TAIL_BYTES`] of its stderr.
pub(crate) async fn run(
    id: String,
    served: Served,
    grace: Duration,
    stop: oneshot::Receiver<()>,
) -> HelperReply {
    let Served {
        group, mut child, ..
    } = served;
    let tail = child
        .stderr
        .take()
        .map(|pipe| tokio::spawn(keep_tail(pipe)));
    let ended = tokio::select! {
        status = child.wait() => Some(status),
        _ = stop => None,
    };
    let status = match ended {
        Some(status) => status,
        None => stop_call(&group, &mut child, grace).await,
    };
    group.kill();
    let stderr_tail = match tail {
        Some(tail) => {
            let abort = tail.abort_handle();
            match tokio::time::timeout(STDERR_DRAIN, tail).await {
                Ok(Ok(bytes)) => String::from_utf8_lossy(&bytes).into_owned(),
                Ok(Err(_)) => String::new(),
                Err(_) => {
                    tracing::debug!("a served program's stderr is still open: its tail is cut");
                    abort.abort();
                    String::new()
                }
            }
        }
        None => String::new(),
    };
    match status {
        Ok(status) => exit_frame(id, status, false, Some(stderr_tail)),
        Err(error) => HelperReply::Error {
            id: Some(id),
            code: HelperErrorCode::Io,
            message: format!("waiting for the server failed: {error}"),
        },
    }
}

/// Reads `pipe` to its end, keeping its last [`TAIL_BYTES`].
async fn keep_tail(mut pipe: impl AsyncRead + Unpin) -> Vec<u8> {
    let mut tail = Tail::new(TAIL_BYTES);
    let mut buffer = vec![0; 16 * 1024];
    loop {
        match pipe.read(&mut buffer).await {
            Ok(0) => return tail.into_bytes(),
            Ok(read) => tail.push(&buffer[..read]),
            Err(error) => {
                tracing::debug!(%error, "reading a served program's stderr failed");
                return tail.into_bytes();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{TAIL_BYTES, keep_tail};

    #[tokio::test]
    async fn the_tail_keeps_the_last_bytes_only() {
        let mut bytes = vec![b'a'; TAIL_BYTES + 10];
        bytes.extend_from_slice(b"end");
        let tail = keep_tail(bytes.as_slice()).await;
        assert_eq!(tail.len(), TAIL_BYTES);
        assert!(tail.ends_with(b"aend"));
    }
}
