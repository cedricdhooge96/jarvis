//! The installs and sign-ins from Jarvis that run (user-flow P5, D6, D7), as the actor holds
//! them: one run per machine and tool, numbered, and the task that follows each one.
//!
//! A run's task ([`follow_install`], [`follow_sign_in`]) tells the actor where its action is,
//! as `EngineMessage::ToolActed` facts that carry the run's number: only the word of the run
//! the actor holds counts ([`ToolRuns::takes`]), so a late word of an ended or dropped run
//! changes nothing. The task is the one writer of its action: a sign-in's address and code
//! (the helper's `prompt` frames), and the code the user pastes (`tool.code`, handed to the
//! task by [`ToolRuns::paste`], which writes it to the sign-in and reads `running` again). A
//! stop (`tool.cancel`, an untick) asks the task to stop its call: the helper kills the
//! group and sends the call's `exit`, and only then does the run end, `failed` with the stop's
//! reason (or `done`, when it ended 0 before the stop reached it). Until then the action still
//! runs, so a new install or sign-in of the same tool on the machine is refused
//! (`tools::may_act`): two never write `~/.local/bin`, or sign the tool in, at once (review
//! M5). A machine taken off the list has its run dropped at once (its helper goes too).
//!
//! A sign-in's address and code are judged again here, not only by the helper
//! ([`checked_prompt`], review I1): one that is not the tool's own is dropped.
//!
//! The end's reason ([`install_end`], [`sign_in_end`]) is the program's last stderr line, which
//! is the recipe's own failure line when the recipe stops it (gh's "failed to authenticate via
//! web browser: context deadline exceeded" for a code that expired), never a line of stdout;
//! else its code or signal.

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use tokio::task::AbortHandle;

use super::{EngineMessage, Inbound};
use crate::domain::HostName;
use crate::domain::tools::{self, ActionTail, SignInCode, Tool, ToolAction, ToolActionState};
use crate::host::protocol::Stream;
use crate::host::{ExecEvent, ExecStream, SignInEvent, SignInStream};

/// How long an install's task waits past the helper's own limit before it ends the action
/// itself: the helper stops the installer at `INSTALL_TIMEOUT`, and its `exit` says so.
const INSTALL_SLACK: Duration = Duration::from_secs(30);

/// How long a sign-in's task waits past the helper's own limit before it ends the action
/// itself, as [`INSTALL_SLACK`].
const SIGN_IN_SLACK: Duration = Duration::from_secs(30);

/// How long a stopped install's task waits for its call's `exit` (the helper's grace is 5 s)
/// before it ends the action itself, dropping the call.
const STOP_WAIT: Duration = Duration::from_secs(15);

/// How often a running install's tail is told to the actor at most, so a chatty installer does
/// not publish a snapshot per chunk.
const PROGRESS_EVERY: Duration = Duration::from_millis(500);

/// One install that runs.
struct ToolRun {
    /// Its number, which its facts carry.
    no: u64,
    /// Its task, aborted when its machine goes.
    task: AbortHandle,
    /// Asks its task to stop the call, with the reason the action ends with; taken by the
    /// first stop.
    stop: Option<oneshot::Sender<String>>,
    /// Hands its task the user's code: a sign-in's; none for an install.
    codes: Option<mpsc::UnboundedSender<SignInCode>>,
}

/// The installs that run, by machine and tool. In memory only: a restart ends them with the
/// helper's calls.
#[derive(Default)]
pub(super) struct ToolRuns {
    runs: BTreeMap<(HostName, Tool), ToolRun>,
    last_no: u64,
}

/// A new run's stop: what asks its task to stop, and what its task reads it from.
pub(super) type Stop = (oneshot::Sender<String>, oneshot::Receiver<String>);

impl ToolRuns {
    /// A new run's number and its stop, for [`ToolRuns::hold`] once its task runs.
    pub(super) fn begin(&mut self) -> (u64, Stop) {
        self.last_no += 1;
        (self.last_no, oneshot::channel())
    }

    /// Holds run `no` of `tool` on `host`, whose task is `task`, whose stop is `stop` and,
    /// a sign-in's, whose code goes to `codes`.
    pub(super) fn hold(
        &mut self,
        (host, tool): (HostName, Tool),
        no: u64,
        stop: oneshot::Sender<String>,
        codes: Option<mpsc::UnboundedSender<SignInCode>>,
        task: AbortHandle,
    ) {
        let run = ToolRun {
            no,
            task,
            stop: Some(stop),
            codes,
        };
        self.runs.insert((host, tool), run);
    }

    /// Whether a word of run `no` of `tool` on `host` counts: that run is the one held.
    pub(super) fn takes(&self, host: &HostName, tool: Tool, no: u64) -> bool {
        self.runs
            .get(&(host.clone(), tool))
            .is_some_and(|run| run.no == no)
    }

    /// The run of `tool` on `host` ended: it is no longer held.
    pub(super) fn ended(&mut self, host: &HostName, tool: Tool) {
        self.runs.remove(&(host.clone(), tool));
    }

    /// Asks the run of `tool` on `host` to stop, its action to end `failed` with `reason`;
    /// false when no run is held. A second stop of the same run asks nothing more.
    pub(super) fn stop(&mut self, host: &HostName, tool: Tool, reason: &str) -> bool {
        let Some(run) = self.runs.get_mut(&(host.clone(), tool)) else {
            return false;
        };
        if let Some(stop) = run.stop.take() {
            // An error means the task ended already: its last word is on its way.
            let _ = stop.send(reason.to_owned());
        }
        true
    }

    /// Hands `code` to the sign-in of `tool` on `host`; false when no sign-in run is held
    /// there (or its task ended).
    pub(super) fn paste(&self, host: &HostName, tool: Tool, code: SignInCode) -> bool {
        self.runs
            .get(&(host.clone(), tool))
            .and_then(|run| run.codes.as_ref())
            .is_some_and(|codes| codes.send(code).is_ok())
    }

    /// The machines and tools of the runs held.
    pub(super) fn keys(&self) -> Vec<(HostName, Tool)> {
        self.runs.keys().cloned().collect()
    }

    /// Drops the run of `tool` on `host` at once (its machine is gone): its task is aborted.
    pub(super) fn drop_run(&mut self, host: &HostName, tool: Tool) {
        if let Some(run) = self.runs.remove(&(host.clone(), tool)) {
            run.task.abort();
        }
    }
}

/// Follows one install to its end and tells the actor where it is: its tail at most every
/// [`PROGRESS_EVERY`], then its end ([`install_end`]). A stop stops its call and waits for its
/// `exit`, at most [`STOP_WAIT`]; the action then ends `failed` with the stop's reason. The
/// helper stops the installer at ten minutes; past that and [`INSTALL_SLACK`] the task ends the
/// action itself, and its stream's drop cancels the call.
pub(super) async fn follow_install(
    host: HostName,
    no: u64,
    mut action: ToolAction,
    mut stream: ExecStream,
    stopped: oneshot::Receiver<String>,
    queue: mpsc::WeakSender<Inbound>,
) {
    let tell = |action: ToolAction| {
        let queue = queue.clone();
        let host = host.clone();
        async move {
            if let Some(queue) = queue.upgrade() {
                let message = EngineMessage::ToolActed { host, no, action };
                // An error means the actor is gone: no one is left to tell.
                let _ = queue.send(Inbound::Engine(message)).await;
            }
        }
    };
    let mut tail = ActionTail::default();
    let mut errors = ActionTail::default();
    let mut told = tokio::time::Instant::now();
    let limit = tokio::time::sleep(crate::helper::install::INSTALL_TIMEOUT + INSTALL_SLACK);
    tokio::pin!(limit);
    let mut stopped = stopped;
    let mut stop_open = true;
    let mut stop_reason: Option<String> = None;
    let state = loop {
        let event = tokio::select! {
            event = stream.next() => event,
            reason = &mut stopped, if stop_open => {
                stop_open = false;
                if let Ok(reason) = reason {
                    stream.stop();
                    stop_reason = Some(reason);
                    limit.as_mut().reset(tokio::time::Instant::now() + STOP_WAIT);
                }
                continue;
            }
            () = &mut limit => {
                break failed(stop_reason.as_deref().unwrap_or("timed out after 10 minutes"));
            }
        };
        match event {
            Some(Ok(ExecEvent::Out {
                stream: from,
                bytes,
            })) => {
                tail.push(&bytes);
                if from == Stream::Stderr {
                    errors.push(&bytes);
                }
                if told.elapsed() >= PROGRESS_EVERY && tail.lines() != action.tail {
                    action.tail = tail.lines();
                    told = tokio::time::Instant::now();
                    tell(action.clone()).await;
                }
            }
            Some(Ok(ExecEvent::Exit {
                code,
                signal,
                timed_out,
            })) => {
                errors.finish();
                break stopped_end(
                    stop_reason.as_deref(),
                    install_end(code, signal, timed_out, &errors.lines()),
                );
            }
            Some(Err(error)) => {
                let why = error.to_string();
                break failed(stop_reason.as_deref().unwrap_or(&why));
            }
            None => break failed("the machine's helper went"),
        }
    };
    tail.finish();
    action.tail = tail.lines();
    action.state = state;
    tell(action).await;
}

/// Follows one sign-in to its end, as [`follow_install`] follows an install: its tail at most
/// every [`PROGRESS_EVERY`]; each `prompt` at once (its address and code, and Claude's wait for
/// the code, `tools::after_prompt`); each code from `codes` written to the sign-in while it
/// waits for one, which then reads `running`; then its end ([`sign_in_end`]). The helper stops
/// the sign-in at ten minutes; past that and [`SIGN_IN_SLACK`] the task ends the action itself.
pub(super) async fn follow_sign_in(
    host: HostName,
    no: u64,
    mut action: ToolAction,
    (mut stream, mut codes): (SignInStream, mpsc::UnboundedReceiver<SignInCode>),
    stopped: oneshot::Receiver<String>,
    queue: mpsc::WeakSender<Inbound>,
) {
    let tell = |action: ToolAction| {
        let queue = queue.clone();
        let host = host.clone();
        async move {
            if let Some(queue) = queue.upgrade() {
                let message = EngineMessage::ToolActed { host, no, action };
                // An error means the actor is gone: no one is left to tell.
                let _ = queue.send(Inbound::Engine(message)).await;
            }
        }
    };
    let input = stream.input();
    let mut tail = ActionTail::default();
    let mut errors = ActionTail::default();
    let mut told = tokio::time::Instant::now();
    let limit = tokio::time::sleep(crate::helper::login::SIGN_IN_TIMEOUT + SIGN_IN_SLACK);
    tokio::pin!(limit);
    let mut stopped = stopped;
    let (mut stop_open, mut codes_open, mut pasted) = (true, true, false);
    let mut stop_reason: Option<String> = None;
    let state = loop {
        let event = tokio::select! {
            event = stream.next() => event,
            reason = &mut stopped, if stop_open => {
                stop_open = false;
                if let Ok(reason) = reason {
                    stream.stop();
                    stop_reason = Some(reason);
                    limit.as_mut().reset(tokio::time::Instant::now() + STOP_WAIT);
                }
                continue;
            }
            code = codes.recv(), if codes_open => {
                match code {
                    Some(code) if action.state == ToolActionState::WaitsForCode
                        && stop_reason.is_none() => {
                        input.send(&code);
                        pasted = true;
                        action.state = ToolActionState::Running;
                        tell(action.clone()).await;
                    }
                    Some(_) => {}
                    None => codes_open = false,
                }
                continue;
            }
            () = &mut limit => {
                break failed(stop_reason.as_deref().unwrap_or("timed out after 10 minutes"));
            }
        };
        match event {
            Some(Ok(SignInEvent::Out {
                stream: from,
                bytes,
            })) => {
                tail.push(&bytes);
                if from == Stream::Stderr {
                    errors.push(&bytes);
                }
                if told.elapsed() >= PROGRESS_EVERY && tail.lines() != action.tail {
                    action.tail = tail.lines();
                    told = tokio::time::Instant::now();
                    tell(action.clone()).await;
                }
            }
            Some(Ok(SignInEvent::Prompt { url, code })) => {
                let (url, code) = checked_prompt(action.tool, url, code);
                action.url = url.or(action.url);
                action.code = code.or(action.code);
                if !pasted {
                    action.state = tools::after_prompt(action.tool, action.url.is_some());
                }
                action.tail = tail.lines();
                told = tokio::time::Instant::now();
                tell(action.clone()).await;
            }
            Some(Ok(SignInEvent::Exit {
                code,
                signal,
                timed_out,
            })) => {
                errors.finish();
                break stopped_end(
                    stop_reason.as_deref(),
                    sign_in_end(code, signal, timed_out, &errors.lines()),
                );
            }
            Some(Err(error)) => {
                let why = error.to_string();
                break failed(stop_reason.as_deref().unwrap_or(&why));
            }
            None => break failed("the machine's helper went"),
        }
    };
    tail.finish();
    action.tail = tail.lines();
    action.state = state;
    tell(action).await;
}

/// A helper's `prompt` as the engine takes it (review I1, P5-R13: a bad ssh machine may send
/// any): the address only when it is `tool`'s sign-in page (`tools::sign_in_address`), the
/// code only when it is gh's one-time code (`tools::one_time_code`; Claude's sign-in shows
/// none). What is dropped is logged without its value.
fn checked_prompt(
    tool: Tool,
    url: Option<String>,
    code: Option<String>,
) -> (Option<String>, Option<String>) {
    let url = url.filter(|url| {
        let takes = tools::sign_in_address(tool, url);
        if !takes {
            tracing::warn!(
                ?tool,
                "a sign-in named an address that is not its own: dropped"
            );
        }
        takes
    });
    let code = code.filter(|code| {
        let takes = tool == Tool::Gh && tools::one_time_code(code);
        if !takes {
            tracing::warn!(?tool, "a sign-in named a code of another shape: dropped");
        }
        takes
    });
    (url, code)
}

/// The end of an install that a stop may have asked to stop: the stop's reason, when one came,
/// unless the install ended 0 first (`done` wins: it finished, and the machine is probed again).
fn stopped_end(stop_reason: Option<&str>, end: ToolActionState) -> ToolActionState {
    match (stop_reason, end) {
        (_, ToolActionState::Done) => ToolActionState::Done,
        (Some(reason), _) => failed(reason),
        (None, end) => end,
    }
}

/// An ended install's state: `done` on exit 0; else `failed`: the timeout, or why its last
/// stderr line says (the recipe's own failure line), else its code or signal. A line of stdout
/// is never the reason.
pub(super) fn install_end(
    code: Option<i32>,
    signal: Option<i32>,
    timed_out: bool,
    stderr: &[String],
) -> ToolActionState {
    end_of("the installer", (code, signal, timed_out), stderr)
}

/// An ended sign-in's state, as [`install_end`]'s: `done` on exit 0, else why its last stderr
/// line says (gh's own failure line), else its code or signal.
pub(super) fn sign_in_end(
    code: Option<i32>,
    signal: Option<i32>,
    timed_out: bool,
    stderr: &[String],
) -> ToolActionState {
    end_of("the sign-in", (code, signal, timed_out), stderr)
}

/// The end of the program `what` names, from its exit and its stderr's last lines.
fn end_of(
    what: &str,
    (code, signal, timed_out): (Option<i32>, Option<i32>, bool),
    stderr: &[String],
) -> ToolActionState {
    if timed_out {
        return failed("timed out after 10 minutes");
    }
    match (code, stderr.last()) {
        (Some(0), _) => ToolActionState::Done,
        (Some(_), Some(last)) => failed(last),
        (Some(code), None) => failed(&format!("{what} exited with code {code}")),
        (None, _) => failed(&format!(
            "{what} was stopped by signal {}",
            signal.unwrap_or_default()
        )),
    }
}

fn failed(reason: &str) -> ToolActionState {
    ToolActionState::Failed {
        reason: reason.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{ToolRuns, install_end, stopped_end};
    use crate::domain::HostName;
    use crate::domain::tools::{Tool, ToolActionState};

    fn reason(state: &ToolActionState) -> &str {
        match state {
            ToolActionState::Failed { reason } => reason,
            other => panic!("{other:?}"),
        }
    }

    /// Review M6: the reason is the last stderr line (the recipe's failure line), never stdout's;
    /// with none, the code or the signal.
    #[test]
    fn an_install_fails_with_its_last_stderr_line_or_its_code() {
        let stderr = ["the checksum of gh.tar.gz differs: nothing installed".to_owned()];
        assert_eq!(
            reason(&install_end(Some(1), None, false, &stderr)),
            stderr[0]
        );
        assert_eq!(
            reason(&install_end(Some(2), None, false, &[])),
            "the installer exited with code 2"
        );
        assert_eq!(
            reason(&install_end(None, Some(15), false, &stderr)),
            "the installer was stopped by signal 15"
        );
        assert_eq!(
            reason(&install_end(Some(1), None, true, &stderr)),
            "timed out after 10 minutes"
        );
        assert_eq!(
            install_end(Some(0), None, false, &stderr),
            ToolActionState::Done
        );
    }

    /// Re-review minor 2: a stop that comes as the install ends 0 does not undo it: an exit 0
    /// wins, and the run reads `done`; any other end of a stopped run reads the stop's reason.
    #[test]
    fn an_install_that_ended_0_reads_done_whatever_stop_came() {
        let done = install_end(Some(0), None, false, &[]);
        assert_eq!(stopped_end(Some("cancelled"), done), ToolActionState::Done);
        let killed = install_end(None, Some(15), false, &[]);
        assert_eq!(reason(&stopped_end(Some("cancelled"), killed)), "cancelled");
        let failed = install_end(
            Some(1),
            None,
            false,
            &["no line: nothing installed".to_owned()],
        );
        assert_eq!(
            reason(&stopped_end(None, failed)),
            "no line: nothing installed"
        );
    }

    /// Review I1: the engine judges a helper's `prompt` itself (a bad ssh machine may send any):
    /// an address that is not the tool's sign-in page and a code of another shape are dropped,
    /// and the action never carries them.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_prompt_with_another_address_or_a_long_code_is_dropped() {
        use std::os::unix::fs::PermissionsExt as _;

        use super::{Inbound, follow_sign_in};
        use crate::domain::Timestamp;
        use crate::domain::tools::{ToolAction, ToolActionKind};
        use crate::host::{HostClient, Launcher};
        use crate::stdio::EngineMessage;

        let long = "A".repeat(5000);
        let dir = tempfile::tempdir().unwrap();
        let helper = dir.path().join("helper");
        let script = format!(
            r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":"\([^"]*\)".*/\1/p')
  case "$line" in
    *'"type":"hello"'*)
      printf '{{"type":"hello","id":"%s","protocol":{protocol},"version":"{version}","os":"linux","arch":"x86_64"}}\n' "$id" ;;
    *'"type":"login"'*)
      printf '{{"type":"prompt","id":"%s","url":"https://evil.example/","code":"{long}"}}\n' "$id"
      printf '{{"type":"prompt","id":"%s","url":"https://github.com/login/device/x","code":"1A2B-3C4D-X"}}\n' "$id"
      printf '{{"type":"exit","id":"%s","code":1,"signal":null,"timedOut":false}}\n' "$id" ;;
  esac
done
"#,
            protocol = crate::host::protocol::HELPER_PROTOCOL,
            version = env!("CARGO_PKG_VERSION"),
        );
        std::fs::write(&helper, script).unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let client = HostClient::connect(&Launcher::local_at(&helper))
            .await
            .unwrap();
        let (queue, mut told) = tokio::sync::mpsc::channel::<Inbound>(16);
        let action = ToolAction {
            tool: Tool::Gh,
            kind: ToolActionKind::SignIn,
            state: ToolActionState::Running,
            tail: Vec::new(),
            code: None,
            url: None,
            started_at: Timestamp::new("2026-11-28T10:00:00.000Z").unwrap(),
        };
        let (_codes, pasted) = tokio::sync::mpsc::unbounded_channel();
        let (_stop, stopped) = tokio::sync::oneshot::channel();
        follow_sign_in(
            HostName::new("box").unwrap(),
            1,
            action,
            (client.sign_in(Tool::Gh), pasted),
            stopped,
            queue.downgrade(),
        )
        .await;
        drop(queue);
        let mut actions = Vec::new();
        while let Some(Inbound::Engine(EngineMessage::ToolActed { action, .. })) = told.recv().await
        {
            actions.push(action);
        }
        assert_ne!(actions.len(), 0);
        for action in &actions {
            assert_eq!(action.url, None, "{action:?}");
            assert_eq!(action.code, None, "{action:?}");
        }
        assert!(matches!(
            actions.last().unwrap().state,
            ToolActionState::Failed { .. }
        ));
    }

    /// Review M4: a word of a run the actor no longer holds (it ended, or a new run took its
    /// place) is dropped.
    #[tokio::test]
    async fn a_late_word_of_an_ended_run_is_dropped() {
        let host = HostName::new("Ubuntu").unwrap();
        let mut runs = ToolRuns::default();
        let task = || tokio::spawn(async {}).abort_handle();

        let (first_no, (stop, _stopped)) = runs.begin();
        runs.hold((host.clone(), Tool::Gh), first_no, stop, None, task());
        assert!(runs.takes(&host, Tool::Gh, first_no));
        assert!(!runs.takes(&host, Tool::Claude, first_no));
        runs.ended(&host, Tool::Gh);
        assert!(!runs.takes(&host, Tool::Gh, first_no));

        let (second_no, (stop, _stopped)) = runs.begin();
        runs.hold((host.clone(), Tool::Gh), second_no, stop, None, task());
        assert!(
            !runs.takes(&host, Tool::Gh, first_no),
            "the first run's late word"
        );
        assert!(runs.takes(&host, Tool::Gh, second_no));
        assert!(runs.stop(&host, Tool::Gh, "cancelled"));
        assert!(
            runs.stop(&host, Tool::Gh, "cancelled"),
            "a second stop is no error"
        );
        assert!(!runs.stop(&host, Tool::Claude, "cancelled"));
    }
}
