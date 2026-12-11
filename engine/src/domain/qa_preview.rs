//! How the QA serves the change (issue #85): some behaviour exists only in a production build
//! (a rate limit, a cache, a header a production server sets), and a dev server cannot show it.
//!
//! - The Setup row `previewServer` ("Production preview", [`PreviewServer`], a machine row: it
//!   names commands a Worker runs) is a second way to serve a repository: its build command and
//!   its start command. Its port is the QA port (`qa_port::port_of_qa`: the fixed QA port, else
//!   the Worker's own), so a sign-in works on the same address as in dev, and the fixed port's
//!   one Item at a time holds for it too.
//! - The QA author chooses the mode of each plan ([`QaServe`], its answer's `serve`): `dev` or
//!   `preview`, the number of instances (1 to [`MAX_INSTANCES`]) and one sentence why. The QA
//!   card shows it ([`mode_words`], the card's `serve`). An answer with no `serve` is the dev
//!   server, one instance, as before.
//! - The author runs on the QA server the engine started (bounded resources, Task 11:
//!   `rules::Work::ServeQa`), so a plan that needs more ([`needs_serving`]: a preview, or more
//!   than one instance) is served at the card's commit ([`after_plan`]). This is the one QA
//!   serve the session still does: the same session is resumed with [`serve_text`] (the build, the
//!   start, the port, the environment values) while its card is open, the card's `serve.state`
//!   [`PreviewState::Serving`], `next` [`serving_next`]. The Worker's reply at its card ends
//!   that turn ([`served`]): [`PreviewState::Served`], and the card's readiness check runs then
//!   (issue #84), not before.
//! - A plan in mode `preview` with no production preview in the Setup asks its card at once,
//!   with [`PreviewState::Missing`] (the HUD's message before the first test) and the history
//!   line [`NO_PREVIEW_LINE`]: the user may serve a production build by hand, or add the row.
//!
//! The serve is a `qa-serve:` message: the pause holds it as it holds every `qa-serve:`. Under
//! the write guard it is the line [`WOULD_SERVE`] and nothing is sent.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use super::HudState;
use super::commands::pending_work;
use super::flow_step::FlowStep;
use super::ids::{InboxId, ItemId, QuestionId, Timestamp};
use super::inbox::InboxDoc;
use super::item::{Class, Item, PendingWork, WorkerState, has_live_worker};
use super::qa_port::{ServerEnvValue, filled, port_of_qa};
use super::qa_ready::QaReady;
use super::qa_run::open_card;
use super::question::Question;
use super::repo_setup::{Command, setup_of};
use super::rules::Work;
use super::worker::sha12;

/// The most instances a plan may ask for.
pub const MAX_INSTANCES: u8 = 4;

/// The lead of the `next` of an Item whose Worker serves the plan's mode at its open card:
/// "serves the production preview, 2 instances" ([`serving_next`]).
pub(crate) const SERVES: &str = "serves the ";

/// The lead of the history line of a serve sent to the Worker: "QA serve sent at <sha12>: <mode>".
pub(crate) const SERVE_SENT: &str = "QA serve sent at ";

/// The history line of a serve under the write guard: nothing is sent.
pub(crate) const WOULD_SERVE: &str = "would serve the QA plan's mode";

/// The history line of a plan in mode `preview` whose Setup has no production preview.
pub(crate) const NO_PREVIEW_LINE: &str =
    "QA needs a production preview, and the Setup has no production preview command";

/// A repository's production preview (the Setup row `previewServer`): how a Worker serves a
/// production build of its commit for QA.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct PreviewServer {
    /// The command that makes the production build: `npm run build`.
    pub build: Command,
    /// The command that serves that build: `npm run start`. It serves on the QA port.
    pub start: Command,
}

/// The way a QA plan is served: the dev server, or the production preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum QaServeMode {
    /// The Worker's dev server (the `qa-serve:` message's).
    Dev,
    /// The Setup's production preview ([`PreviewServer`]).
    Preview,
}

/// How a QA plan is served (the QA author's `serve`, the card's `serve`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct QaServe {
    /// The mode.
    pub mode: QaServeMode,
    /// How many instances run, 1 to [`MAX_INSTANCES`]; the first serves the card's address.
    pub instances: u8,
    /// The author's one sentence why.
    pub why: String,
    /// Where the serve stands, when the plan needs more than the dev server that served the
    /// author ([`needs_serving`]); none for a plain dev plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub state: Option<PreviewState>,
}

/// Where the serve of a plan's mode stands (`QaServe.state`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum PreviewState {
    /// The Worker was asked at `at` to serve the plan's mode; the first test waits for it.
    Serving {
        /// When it was asked.
        at: Timestamp,
    },
    /// The Worker's turn that served it ended at `at`.
    Served {
        /// When it ended.
        at: Timestamp,
    },
    /// The plan needs a production preview and the Setup has none: nothing serves it.
    Missing,
}

/// The author's `serve` (`value`): none when absent or null (the dev server, one instance);
/// else its mode `dev` or `preview`, its `instances` (1 when absent) and its `why`.
///
/// # Errors
/// Why the serve is refused, as the retry quotes it after "the plan: ".
pub(crate) fn parse_serve(value: Option<&Value>) -> Result<Option<QaServe>, String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let object = value
        .as_object()
        .ok_or_else(|| "its serve is no object".to_owned())?;
    let mode = match object.get("mode").and_then(Value::as_str) {
        Some("dev") => QaServeMode::Dev,
        Some("preview") => QaServeMode::Preview,
        _ => return Err("its serve mode is dev or preview".to_owned()),
    };
    let instances = match object.get("instances") {
        None | Some(Value::Null) => 1,
        Some(number) => number
            .as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| (1..=MAX_INSTANCES).contains(n))
            .ok_or_else(|| format!("its serve instances are 1 to {MAX_INSTANCES}"))?,
    };
    let why = object
        .get("why")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|why| !why.is_empty())
        .ok_or_else(|| "its serve has no why".to_owned())?;
    Ok(Some(QaServe {
        mode,
        instances,
        why: why.to_owned(),
        state: None,
    }))
}

/// The `serve` field of the author's `--json-schema`: lenient, as the rest of it; [`parse_serve`]
/// checks it.
#[must_use]
pub(crate) fn serve_schema() -> Value {
    serde_json::json!({
        "type": ["object", "null"],
        "properties": {
            "mode": { "type": "string" },
            "instances": { "type": "integer" },
            "why": { "type": "string" },
        },
    })
}

/// Whether `serve` needs more than the dev server that served the author: a production preview,
/// or more than one instance.
#[must_use]
pub fn needs_serving(serve: &QaServe) -> bool {
    serve.mode == QaServeMode::Preview || serve.instances > 1
}

/// The mode in the card's and the history's words: "production preview, 2 instances",
/// "dev server".
#[must_use]
pub fn mode_words(serve: &QaServe) -> String {
    let mode = match serve.mode {
        QaServeMode::Dev => "dev server",
        QaServeMode::Preview => "production preview",
    };
    if serve.instances > 1 {
        format!("{mode}, {} instances", serve.instances)
    } else {
        mode.to_owned()
    }
}

/// The `next` of an Item whose Worker serves `serve` at its open card: "serves the production
/// preview, 2 instances".
#[must_use]
pub(crate) fn serving_next(serve: &QaServe) -> String {
    format!("{SERVES}{}", mode_words(serve))
}

/// What the QA author reads about the Setup's production preview (its prompt's
/// `{preview}`).
#[must_use]
pub fn author_sentence(preview: Option<&PreviewServer>) -> String {
    match preview {
        Some(preview) => format!(
            "The repository's Setup has a production preview: it builds with `{}` and starts \
             with `{}`.",
            preview.build, preview.start
        ),
        None => "The repository's Setup has no production preview command: a plan in mode \
                 `preview` tells the user so before the first test."
            .to_owned(),
    }
}

/// The `qa-serve:` message that serves `serve` at the open card `(url, sha)` on `port`: the
/// production preview's build and start (`preview`) in place of the engine's QA server, which
/// [`after_plan`] stops first, or the engine's QA server kept (bounded resources, Task 11); the
/// instances
/// after the first on free ports the Worker picks, sharing the same data; the Setup's
/// environment values `env` filled with `port`. The Worker commits nothing and ends with the
/// card's own `QA:` line, so its turn is a reply at its card.
#[must_use]
pub fn serve_text(
    serve: &QaServe,
    preview: Option<&PreviewServer>,
    (url, sha): (&str, &str),
    port: u16,
    env: &[ServerEnvValue],
) -> String {
    let sha = sha12(sha);
    let more = serve.instances.saturating_sub(1);
    let instances = if more == 1 { "instance" } else { "instances" };
    let ports = if more == 1 {
        "a free port"
    } else {
        "free ports"
    };
    let mut sentences = Vec::new();
    if let (QaServeMode::Preview, Some(preview)) = (serve.mode, preview) {
        let others = if more > 0 {
            format!(
                ", and {more} more {instances} of the same build on {ports} of your choice, so \
                 that every instance shares the same data"
            )
        } else {
            String::new()
        };
        sentences.push(format!(
            "qa-serve: the QA plan needs a {} ({}). Jarvis stopped its dev server on port \
             {port}; stop any dev server you started on it. Build commit {sha} with `{}`, then \
             start it with `{}` on port {port}{others}.",
            mode_words(serve),
            serve.why,
            preview.build,
            preview.start
        ));
    } else {
        sentences.push(format!(
            "qa-serve: the QA plan needs the {} ({}). The dev server on port {port} serves \
             commit {sha} and stays: start {more} more {instances} of it on {ports} of your \
             choice, so that every instance shares the same data.",
            mode_words(serve),
            serve.why
        ));
    }
    if !env.is_empty() {
        let list: Vec<String> = filled(env, port)
            .into_iter()
            .map(|value| format!("`{value}`"))
            .collect();
        sentences.push(format!(
            "Set these environment values in each instance's environment, over any value a \
             copied file holds: {}.",
            list.join(", ")
        ));
    }
    sentences.push(format!(
        "Keep every instance running: the QA card stays open. Commit nothing, and end with the \
         same line 'QA: {url} @ {sha}'."
    ));
    sentences.join(" ")
}

/// The card's `serve`, when it is a `qa` card.
fn serve_of(question: &mut Question) -> Option<&mut QaServe> {
    match question {
        Question::Qa { serve, .. } => serve.as_mut(),
        _ => None,
    }
}

/// What the commit of Item `item`'s new QA card `id` does about its plan's mode, in `next` at
/// `now` (issue #85). None when the plan needs nothing more than the dev server that served the
/// author ([`needs_serving`]): the readiness check goes on as before. Else:
///
/// - a preview with no production preview in the Setup: the card's state
///   [`PreviewState::Missing`] and the line [`NO_PREVIEW_LINE`]; no work, and the readiness
///   check runs on the dev server as before (`None` too);
/// - under the write guard: the line [`WOULD_SERVE`], nothing sent (`Some`, empty);
/// - else the Worker's session resumed with [`serve_text`] (it waits at its card: it answers
///   there, `answers_at_qa`), after the stop of the engine's QA server for a preview
///   ([`Work::StopQa`], bounded resources Task 11: the preview takes its port), the card [`PreviewState::Serving`] and, with a readiness check,
///   `ready` [`QaReady::Restarting`], so the check runs after the serve; `next`
///   [`serving_next`] and the line [`SERVE_SENT`]. A Worker with no session: the line and
///   nothing sent, as a restart's.
pub(crate) fn after_plan(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (item, id): (&ItemId, &QuestionId),
    (guarded, now): (bool, &Timestamp),
) -> Option<Vec<Work>> {
    let repo = next.items.get(item)?.repo.as_str().to_owned();
    let setup = setup_of(next, inbox, &repo);
    let Question::Qa { env, serve, .. } = next.questions.get(id)? else {
        return None;
    };
    let serve = serve.clone().filter(needs_serving)?;
    let (url, sha) = (env.url.clone(), env.sha.clone());
    let preview = setup.preview_server.value.clone();
    let it = next.items.get_mut(item)?;
    if serve.mode == QaServeMode::Preview && preview.is_none() {
        it.add_line(now, NO_PREVIEW_LINE.to_owned());
        if let Some(serve) = next.questions.get_mut(id).and_then(serve_of) {
            serve.state = Some(PreviewState::Missing);
        }
        return None;
    }
    if guarded {
        it.add_line(now, format!("{WOULD_SERVE}: {}", mode_words(&serve)));
        return Some(Vec::new());
    }
    let worker_port = it.worker.as_ref().and_then(|worker| worker.port);
    let port = port_of_qa(&setup, &url, worker_port)?;
    let text = serve_text(
        &serve,
        preview.as_ref(),
        (&url, &sha),
        port,
        &setup.server_env.value,
    );
    // Bounded resources, Task 11: a production preview takes the port of the engine's QA
    // server, so that server stops first; more dev instances keep it.
    let stops = serve.mode == QaServeMode::Preview && super::checks::engine_serves_qa(it);
    let worker = it.worker.as_mut()?;
    let session_id = worker.session_id.clone()?;
    worker.pending = Some(PendingWork::Resume {
        stop: worker.id.clone(),
        session_id,
        text,
        since: u64::try_from(now.epoch_millis()).ok(),
        rule: None,
        docs: Vec::new(),
    });
    worker.state = WorkerState::Working;
    worker.delivered = true;
    worker.answers_at_qa = true;
    let mut work = Vec::new();
    if stops {
        work.push(Work::StopQa {
            item: item.clone(),
            target: super::qa_port::QaFor::Item,
        });
    }
    work.extend(pending_work(item, worker, false));
    it.next = Some(serving_next(&serve));
    it.add_line(
        now,
        format!("{SERVE_SENT}{}: {}", sha12(&sha), mode_words(&serve)),
    );
    let checked = setup.qa_ready.value.is_some();
    if let Some(question) = next.questions.get_mut(id) {
        if let Question::Qa { ready, .. } = question
            && checked
        {
            *ready = Some(QaReady::Restarting { at: now.clone() });
        }
        if let Some(serve) = serve_of(question) {
            serve.state = Some(PreviewState::Serving { at: now.clone() });
        }
    }
    Some(work)
}

/// After the Worker's turn at its open QA card ended, in `next` at `now`: a serve of the plan's
/// mode ([`PreviewState::Serving`]) is [`PreviewState::Served`]. Nothing else changes.
pub(crate) fn served(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    now: &Timestamp,
) {
    let Some(id) = open_card(next, inbox, item).map(|(id, _)| id.clone()) else {
        return;
    };
    if let Some(serve) = next.questions.get_mut(&id).and_then(serve_of)
        && matches!(serve.state, Some(PreviewState::Serving { .. }))
    {
        serve.state = Some(PreviewState::Served { at: now.clone() });
    }
}

/// Whether `item`'s Worker serves its QA plan's mode now (bounded resources, Task 11: the
/// exception, a production preview or more instances, that its session runs): a serve went to
/// it ([`SERVE_SENT`]) since its newest `READY:`, its Worker lives, and the Item is in its QA
/// step and neither blocked nor ended. Such a session keeps its Worker's build place while it
/// serves (`worker::FollowedWorker::serves_qa`).
#[must_use]
pub fn serves_the_plans_mode(item: &Item) -> bool {
    let sent = item
        .history
        .values()
        .rev()
        .find(|line| line.starts_with(SERVE_SENT) || line.starts_with("ready at "))
        .is_some_and(|line| line.starts_with(SERVE_SENT));
    sent && has_live_worker(item)
        && item.step == Some(FlowStep::Qa)
        && !matches!(item.class, Class::Blocked | Class::Done | Class::Skipped)
}

/// The words a restart of the QA server adds for a card whose plan's mode was served (issue
/// #85): serve the same mode again. None for a plain dev plan.
#[must_use]
pub fn restart_sentence(
    serve: Option<&QaServe>,
    preview: Option<&PreviewServer>,
) -> Option<String> {
    let serve = serve.filter(|serve| needs_serving(serve))?;
    Some(match (serve.mode, preview) {
        (QaServeMode::Preview, Some(preview)) => format!(
            "The QA plan runs on the {}: restart it from the build of `{}` with `{}`, not with \
             your dev server.",
            mode_words(serve),
            preview.build,
            preview.start
        ),
        _ => format!(
            "The QA plan runs on the {}: restart every instance.",
            mode_words(serve)
        ),
    })
}

#[cfg(test)]
mod tests;
