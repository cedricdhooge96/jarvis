//! The Remote HUD's Tailscale work beside the actor (user-flow P6, Task 9): one task runs every
//! `tailscale` call, one command at a time, so a turn-on, a turn-off and a read never overlap
//! (two `remote.on` in a row run `serve` once: the second finds Jarvis's handler). Each
//! command's outcome comes back on the actor's queue as [`EngineMessage::Remote`], as a host
//! test's steps do: the actor never waits for Tailscale. The task also ticks every
//! [`READ_EVERY`]; the actor reads Tailscale on a tick only while the Remote HUD is on (D9).
//!
//! What each command does (D7, D8, D14):
//! - **On:** reads `status` (not running: stops with D14's line); reads `serve status` and
//!   judges the handler at `/` of 443 (`domain::tailnet::our_handler`): someone else's, or a
//!   Funnel, stops with D8's line and runs nothing; Jarvis's own runs nothing; none, or
//!   Jarvis's old loopback one, runs `serve` for the channel's target.
//! - **Off:** reads `serve status`; runs the off argv only when the handler at `/` is Jarvis's
//!   (or its old one), a Funnel or not (`domain::tailnet::judge_serve` judges the handler at
//!   `/` under a Funnel too, final review I1).
//! - **Remove ours (the start with the Remote HUD off):** the same read and the same rule as
//!   Off, for a handler a cut-off engine left in Tailscale (Task 15). It never shows a
//!   failure: the Remote HUD is off, so the section has nothing to say, and a handler that
//!   was not read stays.
//! - **Read:** reads `status`; while on, reads `serve status` too. When a Funnel came while
//!   Jarvis served, the gateway goes off, and the off argv runs only on Jarvis's own handler at
//!   `/` (a `tailscale funnel` of the user's puts the user's handler there).

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;

use super::{EngineMessage, Inbound};
use crate::domain::tailnet::{
    CallFailure, Channel, FUNNEL_REASON, Handler, ServeJudgement, ServeTarget, TailnetFacts,
    TailnetState, failure_of, judge_serve, not_ready_line, other_handler_line, parse_status,
    served_url,
};
use crate::protocol::ServeView;
use crate::tailnet::Tailnet;

/// How often the Remote HUD reads Tailscale while it is on (D9).
pub(crate) const READ_EVERY: Duration = Duration::from_secs(60);

/// Where Jarvis's handler points and what tells its old one: the actor's, at the command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Judge {
    /// Jarvis's serve target now.
    pub target: ServeTarget,
    /// Jarvis's loopback gateway port (`our_handler`'s `gateway_port`).
    pub gateway_port: u16,
    /// Whether Jarvis served, as far as this engine knows (its view is `on`): a Funnel then
    /// turns the gateway off, and the off argv runs when the handler at `/` is Jarvis's.
    pub served: bool,
}

/// What the actor asks of Tailscale.
#[derive(Debug)]
pub(crate) enum RemoteCommand {
    /// `remote.on`.
    On { req: String, judge: Judge },
    /// `remote.off`.
    Off { req: String, judge: Judge },
    /// The engine's start with the Remote HUD off: removes Jarvis's own handler when
    /// Tailscale still holds it, by the rule of [`RemoteCommand::Off`], and changes nothing in
    /// the HUD. Its outcome is a [`Done::Read`] with nothing in it.
    RemoveOurs { judge: Judge },
    /// `remote.check` (with its `req`), the engine's start or the 60 s tick (none); `judge`
    /// while the Remote HUD is on, so the serve handler is read too.
    Read {
        req: Option<String>,
        judge: Option<Judge>,
    },
}

/// Which command an outcome answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Done {
    On,
    Off,
    Read,
}

/// What a command came to, for the actor to fold in.
#[derive(Debug)]
pub(crate) struct RemoteOutcome {
    /// The request it answers, if any.
    pub req: Option<String>,
    pub done: Done,
    /// The channel of the program found (none: no program).
    pub channel: Option<Channel>,
    /// What `status` said; none when it was not read or failed (the last read stands).
    pub facts: Option<TailnetFacts>,
    /// Jarvis's serve handler as it now stands; none: unchanged.
    pub serve: Option<ServeView>,
    /// `Err` with the line a refused request answers.
    pub result: Result<(), CallFailure>,
    /// A read found a Funnel over the handler Jarvis served and turned it off: the gateway
    /// goes off too.
    pub funnel_off: bool,
}

/// Runs each command in turn until the actor's queue closes, and ticks every [`READ_EVERY`].
pub(crate) async fn run(
    tailnet: Arc<dyn Tailnet>,
    mut commands: mpsc::UnboundedReceiver<RemoteCommand>,
    queue: mpsc::WeakSender<Inbound>,
) {
    let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + READ_EVERY, READ_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let message = tokio::select! {
            command = commands.recv() => match command {
                Some(command) => EngineMessage::Remote(Box::new(perform(&*tailnet, command).await)),
                None => return,
            },
            _ = tick.tick() => EngineMessage::RemoteTick,
        };
        let Some(queue) = queue.upgrade() else {
            return;
        };
        if queue.send(Inbound::Engine(message)).await.is_err() {
            return;
        }
    }
}

async fn perform(tailnet: &dyn Tailnet, command: RemoteCommand) -> RemoteOutcome {
    let channel = tailnet.channel();
    let (req, done) = match &command {
        RemoteCommand::On { req, .. } | RemoteCommand::Off { req, .. } => (
            Some(req.clone()),
            if matches!(command, RemoteCommand::On { .. }) {
                Done::On
            } else {
                Done::Off
            },
        ),
        RemoteCommand::Read { req, .. } => (req.clone(), Done::Read),
        RemoteCommand::RemoveOurs { .. } => (None, Done::Read),
    };
    let mut outcome = RemoteOutcome {
        req,
        done,
        channel,
        facts: None,
        serve: None,
        result: Ok(()),
        funnel_off: false,
    };
    if channel.is_none() {
        outcome.facts = Some(TailnetFacts::default());
        if done == Done::On {
            outcome.result = Err(not_ready_line(&TailnetState::Missing)
                .unwrap_or_else(|| CallFailure::said("Tailscale is missing on this computer.")));
        }
        if done != Done::Read {
            outcome.serve = Some(ServeView::Off);
        }
        return outcome;
    }
    match command {
        RemoteCommand::On { judge, .. } => turn_on(tailnet, &judge, &mut outcome).await,
        RemoteCommand::Off { judge, .. } => turn_off(tailnet, &judge, &mut outcome).await,
        RemoteCommand::Read { judge, .. } => read(tailnet, judge.as_ref(), &mut outcome).await,
        RemoteCommand::RemoveOurs { judge } => {
            // Facts stay unread: the start with the Remote HUD off shows no Tailscale state.
            if let Err(why) = remove_ours(tailnet, &judge).await {
                tracing::info!(reason = %why.failure().reason, "Jarvis's old serve handler stays");
            }
        }
    }
    outcome
}

/// `status --json`, parsed; the failure as the section shows it.
async fn status(tailnet: &dyn Tailnet) -> Result<TailnetFacts, CallFailure> {
    let text = tailnet.status().await.map_err(|error| error.failure())?;
    parse_status(&text).map_err(CallFailure::said)
}

/// The handler at `/` of 443, judged (a Funnel is `Other`, whatever is at `/`).
async fn handler(tailnet: &dyn Tailnet, judge: &Judge) -> Result<Handler, CallFailure> {
    judged(tailnet, judge).await.map(ServeJudgement::handler)
}

/// `serve status`, judged with the Funnel kept apart from the handler at `/` (final review I1).
async fn judged(tailnet: &dyn Tailnet, judge: &Judge) -> Result<ServeJudgement, CallFailure> {
    let text = tailnet
        .serve_status()
        .await
        .map_err(|error| error.failure())?;
    judge_serve(&text, &judge.target, judge.gateway_port).map_err(CallFailure::said)
}

fn failed(failure: &CallFailure) -> ServeView {
    ServeView::Failed {
        reason: failure.reason.clone(),
        link: failure.link.clone(),
        command: failure.command.clone(),
    }
}

fn on_view(facts: &TailnetFacts) -> ServeView {
    ServeView::On {
        url: served_url(facts).unwrap_or_default(),
    }
}

async fn turn_on(tailnet: &dyn Tailnet, judge: &Judge, outcome: &mut RemoteOutcome) {
    let facts = match status(tailnet).await {
        Ok(facts) => facts,
        Err(failure) => {
            outcome.serve = Some(failed(&failure));
            outcome.result = Err(failure);
            return;
        }
    };
    outcome.facts = Some(facts.clone());
    if let Some(line) = not_ready_line(&facts.state) {
        outcome.serve = Some(ServeView::Off);
        outcome.result = Err(line);
        return;
    }
    let found = match handler(tailnet, judge).await {
        Ok(found) => found,
        Err(failure) => {
            outcome.serve = Some(failed(&failure));
            outcome.result = Err(failure);
            return;
        }
    };
    match found {
        Handler::Ours => outcome.serve = Some(on_view(&facts)),
        Handler::Other { target } => {
            let failure = CallFailure::said(other_handler_line(&target));
            outcome.serve = Some(failed(&failure));
            outcome.result = Err(failure);
        }
        Handler::None | Handler::OursOld => {
            let served = match tailnet.serve_on(&judge.target).await {
                Ok(printed) => served_as_asked(tailnet, judge, &printed).await,
                Err(error) => Err(error.failure()),
            };
            match served {
                Ok(()) => outcome.serve = Some(on_view(&facts)),
                Err(failure) => {
                    outcome.serve = Some(failed(&failure));
                    outcome.result = Err(failure);
                }
            }
        }
    }
}

/// Whether a `serve` that exited with success served Jarvis's handler: the real one exits 0
/// when Serve is not enabled on the tailnet, with its enable link on stdout (review I1). So the
/// handler is read again; when it is not Jarvis's, the failure is what `serve` printed.
async fn served_as_asked(
    tailnet: &dyn Tailnet,
    judge: &Judge,
    printed: &str,
) -> Result<(), CallFailure> {
    if handler(tailnet, judge).await? == Handler::Ours {
        return Ok(());
    }
    let failure = failure_of(printed);
    Err(if failure.link.is_some() {
        failure
    } else {
        CallFailure::said("Tailscale did not serve Jarvis's handler.")
    })
}

/// Why Jarvis's own handler was not removed.
enum NotRemoved {
    /// `serve status` was not read: nothing ran (fail-closed toward the user's config).
    Unread(CallFailure),
    /// The off argv ran and failed.
    Kept(CallFailure),
}

impl NotRemoved {
    fn failure(&self) -> &CallFailure {
        match self {
            Self::Unread(failure) | Self::Kept(failure) => failure,
        }
    }
}

/// The off argv runs only when the handler at `/` is Jarvis's own or its old one, a Funnel or
/// not: under a Funnel the handler at `/` may be the user's (final review I1). This is the one
/// rule for removing a handler: a turn-off and the start both use it.
async fn remove_ours(tailnet: &dyn Tailnet, judge: &Judge) -> Result<(), NotRemoved> {
    let judgement = judged(tailnet, judge).await.map_err(NotRemoved::Unread)?;
    if judgement.ours_at_root() {
        tailnet
            .serve_off()
            .await
            .map_err(|error| NotRemoved::Kept(error.failure()))?;
    }
    Ok(())
}

async fn turn_off(tailnet: &dyn Tailnet, judge: &Judge, outcome: &mut RemoteOutcome) {
    outcome.serve = Some(ServeView::Off);
    match remove_ours(tailnet, judge).await {
        Ok(()) => {}
        Err(NotRemoved::Unread(failure)) => {
            // Nothing runs on a handler not read (fail-closed toward the user's config), and
            // the section says Jarvis's handler may still be there (review Minor 3).
            tracing::warn!(reason = %failure.reason, "the Remote HUD went off unread");
            outcome.serve = Some(failed(&CallFailure {
                reason: format!(
                    "Jarvis's serve handler may still be in Tailscale: {}",
                    failure.reason
                ),
                ..failure
            }));
        }
        Err(NotRemoved::Kept(failure)) => {
            tracing::warn!(reason = %failure.reason, "Jarvis's serve handler was not removed");
            outcome.serve = Some(failed(&failure));
        }
    }
}

async fn read(tailnet: &dyn Tailnet, judge: Option<&Judge>, outcome: &mut RemoteOutcome) {
    let facts = match status(tailnet).await {
        Ok(facts) => facts,
        Err(failure) => {
            tracing::info!(reason = %failure.reason, "tailscale status was not read");
            return;
        }
    };
    outcome.facts = Some(facts.clone());
    let Some(judge) = judge else {
        return;
    };
    let judgement = match judged(tailnet, judge).await {
        Ok(judgement) => judgement,
        Err(failure) => {
            tracing::info!(reason = %failure.reason, "tailscale serve status was not read");
            return;
        }
    };
    if judgement.funnel {
        // The gateway goes off too, so the switch and the store agree (review Minor 2). The
        // off argv runs only on Jarvis's own handler at `/`: a `tailscale funnel` of the
        // user's put the user's handler there (final review I1).
        outcome.funnel_off = judge.served;
        if judge.served
            && judgement.ours_at_root()
            && let Err(error) = tailnet.serve_off().await
        {
            tracing::warn!(reason = %error.failure().reason, "Jarvis's handler stayed under a Funnel");
        }
        outcome.serve = Some(failed(&CallFailure::said(FUNNEL_REASON)));
        return;
    }
    outcome.serve = Some(match judgement.at_root {
        Handler::Ours => on_view(&facts),
        Handler::None | Handler::OursOld | Handler::Other { .. } => ServeView::Off,
    });
}

#[cfg(test)]
mod tests {
    use super::{Done, Judge, RemoteCommand, perform};
    use crate::domain::tailnet::{CallFailure, Channel, ServeTarget};
    use crate::protocol::ServeView;
    use crate::tailnet::{Call, CallError, Tailnet};

    /// A Tailscale whose `serve status` fails; an off would be counted.
    #[derive(Default)]
    struct UnreadableHandler {
        offs: std::sync::Mutex<u32>,
    }

    impl Tailnet for UnreadableHandler {
        fn channel(&self) -> Option<Channel> {
            Some(Channel::Loopback)
        }

        fn status(&self) -> Call<'_> {
            Box::pin(async { Ok(String::new()) })
        }

        fn serve_status(&self) -> Call<'_> {
            Box::pin(async {
                Err(CallError::Failed(CallFailure::said(
                    "Tailscale did not answer within 10 s.",
                )))
            })
        }

        fn serve_on(&self, _target: &ServeTarget) -> Call<'_> {
            Box::pin(async { Ok(String::new()) })
        }

        fn serve_off(&self) -> Call<'_> {
            *self.offs.lock().unwrap() += 1;
            Box::pin(async { Ok(String::new()) })
        }
    }

    /// Review Minor 3: a turn-off that cannot read the handler runs nothing, and the section
    /// says Jarvis's handler may still be in Tailscale.
    #[tokio::test]
    async fn a_turn_off_that_cannot_read_the_handler_shows_failed() {
        let tailnet = UnreadableHandler::default();
        let judge = Judge {
            target: ServeTarget::Loopback(18765),
            gateway_port: 18765,
            served: true,
        };

        let outcome = perform(
            &tailnet,
            RemoteCommand::Off {
                req: "r".to_owned(),
                judge,
            },
        )
        .await;

        assert_eq!(outcome.done, Done::Off);
        assert_eq!(outcome.result, Ok(()));
        assert_eq!(*tailnet.offs.lock().unwrap(), 0, "no off argv ran");
        assert_eq!(
            outcome.serve,
            Some(ServeView::Failed {
                reason: "Jarvis's serve handler may still be in Tailscale: Tailscale did not answer within 10 s.".to_owned(),
                link: None,
                command: None,
            })
        );
    }

    /// A Tailscale that answers `serve status` from the fake's state and takes the off argv as
    /// the real one does: the handler at `/` of 443 goes.
    struct StateTailnet {
        state: std::sync::Mutex<testkit::tailscale::State>,
        offs: std::sync::Mutex<u32>,
    }

    impl StateTailnet {
        /// With one handler at `/` of 443 pointing at `target`.
        fn serving(target: &str) -> Self {
            let mut state = testkit::tailscale::State::default();
            state
                .handlers
                .entry(443)
                .or_default()
                .insert("/".to_owned(), target.to_owned());
            Self {
                state: std::sync::Mutex::new(state),
                offs: std::sync::Mutex::new(0),
            }
        }

        fn target_at_root(&self) -> Option<String> {
            self.state
                .lock()
                .unwrap()
                .handlers
                .get(&443)
                .and_then(|paths| paths.get("/").cloned())
        }
    }

    impl Tailnet for StateTailnet {
        fn channel(&self) -> Option<Channel> {
            Some(Channel::Loopback)
        }

        fn status(&self) -> Call<'_> {
            Box::pin(async { Ok(String::new()) })
        }

        fn serve_status(&self) -> Call<'_> {
            let text = self.state.lock().unwrap().serve_status_json().to_string();
            Box::pin(async move { Ok(text) })
        }

        fn serve_on(&self, _target: &ServeTarget) -> Call<'_> {
            Box::pin(async { Ok(String::new()) })
        }

        fn serve_off(&self) -> Call<'_> {
            *self.offs.lock().unwrap() += 1;
            if let Some(paths) = self.state.lock().unwrap().handlers.get_mut(&443) {
                paths.remove("/");
            }
            Box::pin(async { Ok(String::new()) })
        }
    }

    fn off_judge() -> Judge {
        Judge {
            target: ServeTarget::Loopback(18765),
            gateway_port: 18765,
            served: false,
        }
    }

    /// Task 15: an engine that starts with the Remote HUD off removes Jarvis's own handler,
    /// the one a cut-off engine left in Tailscale. The rule is `turn_off`'s: a handler that
    /// is not Jarvis's stays.
    #[tokio::test]
    async fn at_start_with_the_remote_hud_off_jarviss_own_handler_is_removed() {
        let ours = StateTailnet::serving("http://127.0.0.1:18765");
        let outcome = perform(&ours, RemoteCommand::RemoveOurs { judge: off_judge() }).await;
        assert_eq!(*ours.offs.lock().unwrap(), 1);
        assert_eq!(ours.target_at_root(), None);
        assert_eq!(outcome.result, Ok(()));
        assert_eq!(outcome.serve, None, "the HUD shows nothing new");

        let users = StateTailnet::serving("http://127.0.0.1:3000");
        perform(&users, RemoteCommand::RemoveOurs { judge: off_judge() }).await;
        assert_eq!(*users.offs.lock().unwrap(), 0, "no off argv ran");
        assert_eq!(
            users.target_at_root().as_deref(),
            Some("http://127.0.0.1:3000")
        );
    }

    /// A handler that cannot be read is left alone, and the start shows no failure for it: the
    /// Remote HUD is off, so the section has nothing to say.
    #[tokio::test]
    async fn at_start_a_handler_that_cannot_be_read_is_left_alone_and_unreported() {
        let tailnet = UnreadableHandler::default();
        let outcome = perform(&tailnet, RemoteCommand::RemoveOurs { judge: off_judge() }).await;
        assert_eq!(*tailnet.offs.lock().unwrap(), 0);
        assert_eq!(outcome.serve, None);
        assert_eq!(outcome.result, Ok(()));
    }
}
