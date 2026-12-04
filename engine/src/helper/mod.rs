//! The host helper (`jarvis-engine host`): the process that finds clones and runs `claude`,
//! `gh`, `git` and a repository's commands on one host for the controller.
//!
//! Its pure parts are the clone scan and the tool probe; `login_env` reads the login shell's
//! environment before anything else runs (Unix only), and `shell_path` the interactive shell's
//! `PATH` at `hello` (Unix only); `exec` holds the call rules, process groups and output
//! reading, `trust`, `read`, `ports`, `stage`, `transcript` (with `purge`, a session's
//! transcript deleted), `serve` and `command` (a repository command in a worktree, a command
//! reviewer's too) the handlers of those frames (helper protocol 6), and `server` the stdio loop
//! (whose probe also finds the command reviewers on the command `PATH`). Helper protocol 7
//! (user-flow P5) adds `install`, `login` (with `input`) and `clone`, each an engine-owned
//! recipe; they answer `refused` until P5 Tasks 3 to 5. Helper protocol 10 (bounded
//! resources) adds `room` (`room`: free disk and memory, and `sizes`, what a folder takes),
//! `stages` and `unstage` (`stage`) and `procs` (`procs`: the processes in Jarvis's folders). The
//! `--owner` launch argument (not a frame: the protocol stays 10) turns on `pids` (Unix): a file
//! for each running call, and, at the helper's start, the stop of the groups a helper that died
//! left running.

pub(crate) mod clone;
pub mod clones;
pub(crate) mod command;
pub(crate) mod exec;
pub(crate) mod install;
pub(crate) mod login;
#[cfg(unix)]
pub mod login_env;
#[cfg(unix)]
pub(crate) mod pids;
pub(crate) mod ports;
pub mod probe;
pub(crate) mod procs;
pub(crate) mod read;
pub(crate) mod room;
pub(crate) mod serve;
pub mod server;
#[cfg(unix)]
pub(crate) mod shell_path;
pub(crate) mod stage;
pub(crate) mod transcript;
pub(crate) mod trust;
