//! The QA readiness check (issue #84): "ready" means that a signed-in page works now, not that
//! the port answered one time.
//!
//! A repository's Setup may name one check ([`QaReadyCheck`], the Setup row `qaReady`): a path,
//! the status it must answer and, optionally, a saved session ([`QaSession`]: a Playwright
//! storage state file in the Worker's worktree, whose cookies go with the request, and the step
//! that makes a new one). With no such row nothing here runs, and the QA card is as before.
//!
//! - When the QA card is asked ([`first_check`]), and each time the user opens it (the
//!   `checkQaServer` command, [`take_check`]), the card's `ready` is [`QaReady::Checking`] and
//!   the engine sends one request ([`Work::CheckQaReady`], `work/qa_ready.rs`) to the card's
//!   address with the check's path, from this machine, as the user's browser would.
//! - What it read ([`QaReadyRead`]) lands with [`landed`]: [`verdict`] makes it
//!   [`QaReady::Ready`], [`QaReady::NotReady`] ("500 on /api/me") or
//!   [`QaReady::SessionExpired`]. A request with a session that answers 401, 403 or a redirect
//!   the check does not expect is an expired session, not a failed test; so is a session file
//!   with no cookie left that lives ([`session_cookies`]).
//! - The card's Restart the QA server (the `restartQaServer` command, [`take_restart`]) works
//!   while the Worker waits at its card: the same session is resumed with
//!   [`relay::qa_wait_text`] and [`restart_words`] (issue #86's way: the Worker acts, commits
//!   nothing and ends its turn with a short reply), the card [`QaReady::Restarting`]. That turn's
//!   end ([`after_restart`]) checks again. A QA the engine serves (bounded resources, Task 11;
//!   ruling R16) is restarted by the engine itself: no session turn, the line
//!   [`ENGINE_RESTARTS`] and [`Work::ServeQa`] again (which stops the old server first); its
//!   `QaServed` checks the card again (`rules::qa_served_again`). Only a saved session that
//!   expired goes to the session then, with the engine's server left up.
//!
//! The check is a read: the pause, the usage hold and the write guard let it pass. Under the
//! write guard a restart is the line [`WOULD_RESTART`] and nothing is sent.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use super::HudState;
use super::commands::pending_work;
use super::ids::{InboxId, ItemId, QuestionId, Timestamp};
use super::inbox::InboxDoc;
use super::item::{PendingWork, WorkerState};
use super::qa::NO_URL;
use super::qa_run::open_card;
use super::question::Question;
use super::relay::{self, WAITS_FOR_YOUR_QA};
use super::repo_setup::setup_of;
use super::rules::Work;

/// The longest path a check may name.
const MAX_PATH: usize = 512;

/// The longest "step that makes a new session" a Setup may hold.
const MAX_RENEW: usize = 300;

/// The `next` of an Item whose Worker restarts its QA server.
pub(crate) const RESTARTING: &str = "restarting the QA server";

/// The history line of a restart sent to the Worker.
pub(crate) const RESTART_SENT: &str = "QA server restart sent";

/// The history line of a restart of the QA server the engine runs (bounded resources, Task 11):
/// the engine starts it again itself, and the card is checked once it listens.
pub(crate) const ENGINE_RESTARTS: &str = "QA server restarts";

/// The history line of a restart under the write guard: nothing is sent.
pub(crate) const WOULD_RESTART: &str = "would restart the QA server";

/// The note of a command on an Item whose QA card has no readiness check: the Setup names none,
/// or the card has no address.
pub(crate) const NO_CHECK: &str = "the QA card has no readiness check";

/// The note of a check asked while one runs.
pub(crate) const CHECKS_ALREADY: &str = "the QA server is checked already";

/// The note of a restart while the Worker does not wait at its QA card.
pub(crate) const WORKER_BUSY: &str = "the Worker does not wait at its QA card";

/// The lead of the history line of a check that did not find the server ready.
pub(crate) const NOT_READY_LINE: &str = "QA server not ready: ";

/// The lead of the history line of a check that found the saved session expired.
pub(crate) const EXPIRED_LINE: &str = "QA session expired: ";

/// A repository's QA readiness check (the Setup row `qaReady`): the request that must work
/// before the QA card says the server is ready.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct QaReadyCheck {
    /// The path the request asks for, from the card's address: `/api/me`. It starts with one
    /// `/` and may hold a query.
    pub path: String,
    /// The status the path must answer: `200`.
    pub status: u16,
    /// The saved session the request sends; none: the request goes signed out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub session: Option<QaSession>,
}

/// A saved session a [`QaReadyCheck`] sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct QaSession {
    /// The session file, a Playwright storage state (`{"cookies": [...]}`), relative to the
    /// Worker's worktree: `.auth/admin.json`.
    pub file: String,
    /// The step that makes a new session, shown when it expired and sent to the Worker on a
    /// restart: `npm run auth:save`. None: "sign in again and save the session to <file>".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub renew: Option<String>,
}

impl QaReadyCheck {
    /// Why this check is none: a path that does not start with exactly one `/` or holds a space
    /// or a control sign, a status outside 100 to 599, a session file that is not a relative
    /// path inside the worktree, or a renew step that is blank or not one line. None when it
    /// keeps them all.
    #[must_use]
    pub fn refusal(&self) -> Option<String> {
        let path = &self.path;
        if !path.starts_with('/') || path.starts_with("//") {
            return Some("its path must start with one /".to_owned());
        }
        if path.len() > MAX_PATH || path.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Some("its path must be one word".to_owned());
        }
        if !(100..=599).contains(&self.status) {
            return Some("its status must be 100 to 599".to_owned());
        }
        self.session.as_ref().and_then(QaSession::refusal)
    }

    /// The step that makes a new session: the Setup's, else the default words.
    fn renew_words(&self) -> Option<String> {
        self.session.as_ref().map(QaSession::renew_step)
    }
}

impl QaSession {
    fn refusal(&self) -> Option<String> {
        let file = self.file.trim();
        let outside = file.is_empty()
            || file != self.file
            || file.starts_with(['/', '\\', '~'])
            || file.chars().nth(1) == Some(':')
            || file.split(['/', '\\']).any(|part| part == "..")
            || file.chars().any(char::is_control);
        if outside {
            return Some("its session file must be a path inside the worktree".to_owned());
        }
        self.renew.as_ref().and_then(|renew| {
            (renew.trim().is_empty() || renew.len() > MAX_RENEW || renew.contains(['\n', '\r']))
                .then(|| "its step for a new session must be one line".to_owned())
        })
    }

    /// The step that makes a new session, in the card's and the Worker's words.
    #[must_use]
    pub fn renew_step(&self) -> String {
        self.renew
            .clone()
            .unwrap_or_else(|| format!("sign in again and save the session to {}", self.file))
    }
}

/// Where a QA card's readiness check stands (`Question::Qa.ready`, issue #84). Absent while the
/// repository's Setup names no check, or the card has no address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum QaReady {
    /// The check asked at `at` has not come back.
    Checking {
        /// When it was asked: its key, so a late result of an earlier check changes nothing.
        at: Timestamp,
    },
    /// The path answered the status the check expects.
    Ready {
        /// When the check was asked.
        at: Timestamp,
        /// What it answered.
        status: u16,
    },
    /// The server is not ready: why, such as `500 on /api/me` or `no answer on /api/me`.
    NotReady {
        /// When the check was asked.
        at: Timestamp,
        /// Why, in a few words.
        reason: String,
    },
    /// The saved session expired: no failed test, a step that makes a new one.
    SessionExpired {
        /// When the check was asked.
        at: Timestamp,
        /// The session file.
        file: String,
        /// The step that makes a new session.
        renew: String,
    },
    /// The Worker was asked at `at` to restart its QA server; its turn's end checks again.
    Restarting {
        /// When the restart was asked.
        at: Timestamp,
    },
}

impl QaReady {
    /// Whether a check or a restart is in flight.
    #[must_use]
    pub fn in_flight(&self) -> bool {
        matches!(self, Self::Checking { .. } | Self::Restarting { .. })
    }
}

/// What one readiness request read (`work/qa_ready.rs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QaReadyRead {
    /// The path answered `status`; `with_session`: the request sent the saved session.
    Answered {
        /// The status.
        status: u16,
        /// Whether the saved session's cookies went with it.
        with_session: bool,
    },
    /// Nothing answered: why (refused, timed out, a bad address).
    NoAnswer(String),
    /// The saved session is gone before any request: why (no file, no cookie that lives).
    SessionGone(String),
}

/// The verdict of `read` for `check`, asked at `at` (the pure rule of issue #84): the status it
/// expects is [`QaReady::Ready`]; with a session sent, a 401, a 403 or a redirect the check does
/// not expect is [`QaReady::SessionExpired`], as is a session gone before the request; any other
/// status is [`QaReady::NotReady`] "<status> on <path>", and no answer "no answer on <path>:
/// <why>".
#[must_use]
pub fn verdict(check: &QaReadyCheck, read: &QaReadyRead, at: &Timestamp) -> QaReady {
    let at = at.clone();
    let expired = |at| QaReady::SessionExpired {
        at,
        file: check
            .session
            .as_ref()
            .map(|session| session.file.clone())
            .unwrap_or_default(),
        renew: check.renew_words().unwrap_or_default(),
    };
    match read {
        QaReadyRead::Answered { status, .. } if *status == check.status => QaReady::Ready {
            at,
            status: *status,
        },
        QaReadyRead::Answered {
            status,
            with_session: true,
        } if signed_out(*status, check.status) => expired(at),
        QaReadyRead::Answered { status, .. } => QaReady::NotReady {
            at,
            reason: format!("{status} on {}", check.path),
        },
        QaReadyRead::SessionGone(_) if check.session.is_some() => expired(at),
        QaReadyRead::SessionGone(why) | QaReadyRead::NoAnswer(why) => QaReady::NotReady {
            at,
            reason: format!("no answer on {}: {why}", check.path),
        },
    }
}

/// Whether `status` says the request was not signed in, when `expected` was asked: a 401, a 403,
/// or a redirect (to a sign-in page) when the check does not expect one.
fn signed_out(status: u16, expected: u16) -> bool {
    matches!(status, 401 | 403) || ((300..400).contains(&status) && !(300..400).contains(&expected))
}

/// The `Cookie` header of a saved session `text` (a Playwright storage state) at `now_secs` (the
/// Unix time): each cookie whose `expires` is `-1` (a session cookie) or later than now, as
/// `name=value`, joined with `; `.
///
/// # Errors
/// Why the session is gone: the text is no storage state, or no cookie in it still lives.
pub fn session_cookies(text: &str, now_secs: i64) -> Result<String, String> {
    let state: Value = serde_json::from_str(text)
        .map_err(|_| "the session file is no storage state".to_owned())?;
    let cookies = state
        .get("cookies")
        .and_then(Value::as_array)
        .ok_or_else(|| "the session file holds no cookies".to_owned())?;
    let live: Vec<String> = cookies
        .iter()
        .filter_map(|cookie| {
            let name = cookie.get("name")?.as_str()?;
            let value = cookie.get("value")?.as_str()?;
            let expires = cookie
                .get("expires")
                .and_then(Value::as_f64)
                .unwrap_or(-1.0);
            #[expect(
                clippy::cast_precision_loss,
                reason = "a Unix time in seconds is far below 2^52"
            )]
            let lives = expires < 0.0 || expires > now_secs as f64;
            lives.then(|| format!("{name}={value}"))
        })
        .collect();
    if live.is_empty() {
        return Err("every cookie of the session expired".to_owned());
    }
    Ok(live.join("; "))
}

/// The session file `file` in the Worker's worktree `worktree`, a path on the Item's machine:
/// joined by that machine's rule ([`super::host::path_on`], P5-R39), so a WSL or ssh machine's
/// path stays POSIX on a Windows controller.
#[must_use]
pub(crate) fn session_path(worktree: &std::path::Path, file: &str) -> std::path::PathBuf {
    super::host::path_on(worktree, file)
}

/// The address the check asks: the card's `url` (a link with no scheme is `http://`) with its
/// host part `localhost`, `127.0.0.1` or `[::1]` replaced by the Worker's machine's QA `address`
/// when it has one (as the HUD's Open link, `qaLink`), and its path and query the check's `path`.
/// None for a card with no address (`n/a`) or one that is no web link.
#[must_use]
pub fn check_url(url: &str, path: &str, address: Option<&str>) -> Option<String> {
    let url = url.trim();
    if url.is_empty() || url == NO_URL {
        return None;
    }
    let with_scheme = if url.contains("://") {
        url.to_owned()
    } else {
        format!("http://{url}")
    };
    let mut parsed = url::Url::parse(&with_scheme).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let local = matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if let Some(address) = address.filter(|_| local) {
        parsed.set_host(Some(address)).ok()?;
    }
    let joined = parsed.join(path).ok()?;
    Some(joined.to_string())
}

/// The Setup's readiness check of `item`'s repository, while it names one.
fn check_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> Option<QaReadyCheck> {
    let repo = state.items.get(item)?.repo.as_str().to_owned();
    setup_of(state, inbox, &repo).qa_ready.value
}

/// Whether `question` is a card the check can ask: a `qa` card with an address.
fn has_address(question: &Question) -> bool {
    matches!(question, Question::Qa { env, .. } if !env.url.trim().is_empty() && env.url != NO_URL)
}

/// The readiness check of the QA card `id` of `item` just asked in `next` at `now` (issue #84):
/// with a check in the Setup and an address on the card, its `ready` is [`QaReady::Checking`] and
/// the work is the request; else nothing changes.
pub(crate) fn first_check(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    id: &QuestionId,
    now: &Timestamp,
) -> Option<Work> {
    check_of(next, inbox, item)?;
    let question = next.questions.get_mut(id)?;
    if !has_address(question) {
        return None;
    }
    set_ready(question, QaReady::Checking { at: now.clone() });
    Some(Work::CheckQaReady {
        item: item.clone(),
        question: id.clone(),
        at: now.clone(),
    })
}

/// `question`'s `ready`, set to `ready`.
fn set_ready(question: &mut Question, ready: QaReady) {
    if let Question::Qa { ready: of, .. } = question {
        *of = Some(ready);
    }
}

/// The `ready` of `question`.
fn ready_of(question: &Question) -> Option<&QaReady> {
    match question {
        Question::Qa { ready, .. } => ready.as_ref(),
        _ => None,
    }
}

/// What a `checkQaServer` command (the user opened the QA card) on Item `item` does in `next` at
/// `now`: the open card's `ready` [`QaReady::Checking`] and the request.
///
/// # Errors
/// The note the command is taken with when nothing changes: no open card or no check
/// ([`NO_CHECK`]), or one in flight ([`CHECKS_ALREADY`]).
pub(crate) fn take_check(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    next: &mut HudState,
    now: &Timestamp,
) -> Result<Vec<Work>, &'static str> {
    let (id, question) = open_card(state, inbox, item).ok_or(NO_CHECK)?;
    if check_of(state, inbox, item).is_none() || !has_address(question) {
        return Err(NO_CHECK);
    }
    if ready_of(question).is_some_and(QaReady::in_flight) {
        return Err(CHECKS_ALREADY);
    }
    first_check(next, inbox, item, id, now)
        .map(|work| vec![work])
        .ok_or(NO_CHECK)
}

/// What the Worker reads on a restart of its QA server, after [`relay::qa_wait_text`]: the
/// card's last verdict `ready` and the check `check`.
#[must_use]
pub fn restart_words(check: &QaReadyCheck, ready: Option<&QaReady>) -> String {
    let goal = format!(
        "Then make sure that {} answers {} on your dev server.",
        check.path, check.status
    );
    match ready {
        Some(QaReady::SessionExpired { file, renew, .. }) => format!(
            "Jarvis's QA readiness check found the saved session at {file} expired. Make a new \
             one: {renew}. {goal}"
        ),
        Some(QaReady::NotReady { reason, .. }) => format!(
            "Jarvis's QA readiness check failed: {reason}. Restart your dev server on the same \
             port, serving the same commit. {goal}"
        ),
        _ => format!(
            "The user asks you to restart your dev server on the same port, serving the same \
             commit. {goal}"
        ),
    }
}

/// What a `restartQaServer` command on Item `item` does in `next` at `now` (issue #84): while its
/// Worker waits at its open QA card ([`WAITS_FOR_YOUR_QA`], `blocked`, a session, no turn in
/// flight), the session resumed with [`relay::qa_wait_text`] and [`restart_words`], the Worker
/// marked `answers_at_qa` (its reply ends at the card again), the card [`QaReady::Restarting`],
/// `next` [`RESTARTING`] and the line [`RESTART_SENT`]. A QA server the engine runs (bounded
/// resources, Task 11) is started again by the engine ([`Work::ServeQa`] on the card's port, the
/// line [`ENGINE_RESTARTS`], the card [`QaReady::Restarting`], the Worker and `next` as they
/// were), unless the card's verdict is an expired saved session, which the session renews with
/// the server left up. Under the write guard the line [`WOULD_RESTART`] and no work.
///
/// # Errors
/// The note the command is taken with when nothing changes: no open card or no check
/// ([`NO_CHECK`]), or a Worker that does not wait at the card ([`WORKER_BUSY`]).
pub(crate) fn take_restart(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    next: &mut HudState,
    now: &Timestamp,
    guarded: bool,
) -> Result<Vec<Work>, &'static str> {
    let (id, question) = open_card(state, inbox, item).ok_or(NO_CHECK)?;
    let check = check_of(state, inbox, item).ok_or(NO_CHECK)?;
    let Question::Qa {
        env, ready, serve, ..
    } = question
    else {
        return Err(NO_CHECK);
    };
    if !has_address(question) {
        return Err(NO_CHECK);
    }
    let it = state.items.get(item).ok_or(NO_CHECK)?;
    let waits = it.next.as_deref() == Some(WAITS_FOR_YOUR_QA)
        && it.worker.as_ref().is_some_and(|worker| {
            worker.state == WorkerState::Blocked
                && worker.session_id.is_some()
                && worker.pending.is_none()
                && !worker.answers_at_qa
        });
    if !waits || ready.as_ref().is_some_and(QaReady::in_flight) {
        return Err(WORKER_BUSY);
    }
    // Bounded resources, Task 11 (ruling R16): the engine restarts the QA server it runs itself;
    // only an expired saved session goes to the session, with the server left up.
    let expired = matches!(ready, Some(QaReady::SessionExpired { .. }));
    let by_engine = super::checks::engine_serves_qa(it) && !expired;
    if guarded {
        next.items
            .get_mut(item)
            .ok_or(NO_CHECK)?
            .add_line(now, WOULD_RESTART.to_owned());
        return Ok(Vec::new());
    }
    if by_engine {
        let setup = setup_of(state, inbox, it.repo.as_str());
        let worker_port = it.worker.as_ref().and_then(|worker| worker.port);
        let port = super::qa_port::port_of_qa(&setup, &env.url, worker_port).ok_or(NO_CHECK)?;
        let work = super::qa_port::serve_qa_work(item, it, &env.sha, port, &setup.server_env.value)
            .ok_or(NO_CHECK)?;
        next.items
            .get_mut(item)
            .ok_or(NO_CHECK)?
            .add_line(now, ENGINE_RESTARTS.to_owned());
        if let Some(question) = next.questions.get_mut(id) {
            set_ready(question, QaReady::Restarting { at: now.clone() });
        }
        return Ok(vec![work]);
    }
    let it = next.items.get_mut(item).ok_or(NO_CHECK)?;
    let mut text = format!(
        "{}\n\n{}",
        relay::qa_wait_text(&env.url, &env.sha),
        restart_words(&check, ready.as_ref())
    );
    // Issue #83: the server runs again with the Setup's environment values, on the card's port.
    let setup = setup_of(state, inbox, it.repo.as_str());
    // Issue #85: a card served on the production preview (or on more instances) is served so
    // again.
    if let Some(sentence) =
        super::qa_preview::restart_sentence(serve.as_ref(), setup.preview_server.value.as_ref())
    {
        text = format!("{text} {sentence}");
    }
    let worker_port = it.worker.as_ref().and_then(|worker| worker.port);
    if let Some(sentence) = super::qa_port::port_of_qa(&setup, &env.url, worker_port)
        .and_then(|port| super::qa_port::env_sentence(&setup.server_env.value, port))
    {
        text = format!("{text} {sentence}");
    }
    let worker = it.worker.as_mut().ok_or(WORKER_BUSY)?;
    let session_id = worker.session_id.clone().ok_or(WORKER_BUSY)?;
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
    let work: Vec<Work> = pending_work(item, worker, false).into_iter().collect();
    it.next = Some(RESTARTING.to_owned());
    it.add_line(now, RESTART_SENT.to_owned());
    if let Some(question) = next.questions.get_mut(id) {
        set_ready(question, QaReady::Restarting { at: now.clone() });
    }
    Ok(work)
}

/// After the Worker's turn that a restart asked ended at its QA card again (`answers_at_qa`), in
/// `next` at `now`: the card's check again, when it was [`QaReady::Restarting`].
pub(crate) fn after_restart(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    now: &Timestamp,
) -> Option<Work> {
    let (id, question) = open_card(next, inbox, item)?;
    if !matches!(ready_of(question), Some(QaReady::Restarting { .. })) {
        return None;
    }
    let id = id.clone();
    first_check(next, inbox, item, &id, now)
}

/// What the check of Item `item`'s QA card `id`, asked at `at`, read (`read`), at `now`: the
/// card's `ready` the [`verdict`] and, for a server that is not ready or a session that expired,
/// its history line. None when that check no longer runs (another since, the card gone or
/// answered, no check in the Setup any more), so a late result changes nothing.
#[must_use]
pub(crate) fn landed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (item, id, at): (&ItemId, &QuestionId, &Timestamp),
    read: &QaReadyRead,
    now: &Timestamp,
) -> Option<HudState> {
    let (open, question) = open_card(state, inbox, item)?;
    if open != id
        || !matches!(ready_of(question), Some(QaReady::Checking { at: since }) if since == at)
    {
        return None;
    }
    let check = check_of(state, inbox, item)?;
    let ready = verdict(&check, read, at);
    let line = match &ready {
        QaReady::NotReady { reason, .. } => Some(format!("{NOT_READY_LINE}{reason}")),
        QaReady::SessionExpired { file, .. } => Some(format!("{EXPIRED_LINE}{file}")),
        _ => None,
    };
    let mut next = state.clone();
    set_ready(next.questions.get_mut(id)?, ready);
    if let (Some(line), Some(it)) = (line, next.items.get_mut(item)) {
        it.add_line(now, line);
    }
    Some(next)
}

#[cfg(test)]
mod tests;
