//! The issue draft (D12, board 4.2): Jarvis drafts a GitHub issue from a `text` request's words,
//! asks the draft card, and carries on with the user's Create or Continue.
//!
//! This module owns the draft call ([`draft_call`]: the rater's model and effort, read-only,
//! a `--json-schema` of [`draft_schema`]; its prompt [`draft_prompt`], `engine/prompts/draft.md`,
//! the words fenced as data; its answer [`draft_of`]) and the draft's rules, which the request
//! rules hand over to:
//!
//! - [`start`]: a `text` request for a repository is taken with its `question` the draft's id
//!   (`<request id>-draft`, [`QuestionId::of_draft`]) and [`Work::DraftIssue`] goes out. From
//!   then on `request::take_request` leaves the request alone: the draft carries it on.
//! - [`drafted`]: the call's answer asks the `draft` Question; a call that failed makes the
//!   words a request Item, as before the draft, with a line that says why.
//! - [`take`]: the `issueDraft` doc. Continue makes a request Item titled with the draft's
//!   title, the What and the Done when lines its engine-only `request_text` ([`item_text`]);
//!   the rater, the planner and the Worker read the two fenced as data; Create sends [`Work::CreateIssue`] with the body
//!   [`issue_body`]. Either closes the card.
//! - [`created`]: the create's result. A created issue becomes the loose Item of the request in
//!   the same commit (its number is never only in flight); the write guard's hold makes a
//!   request Item of the draft's text with the line "would create the issue"; a refusal notes
//!   GitHub's words on the `issueDraft` doc and asks the draft again, with the user's edits and
//!   a later `askedAt`.
//! - [`lost`]: after a restart, a draft whose call was in flight is asked of the call again; a
//!   create in flight is never sent again (a real issue may exist): the draft is asked again,
//!   with a note to look on GitHub first. Work the pause holds is not lost.
//!
//! A request's "Hold for my Yes" (D5) holds the Item the draft makes, whichever it is.
//!
//! Step 1 per flow (D2, P4 Task 6, [`creation_of`]): the request's flow (the user's pick, else
//! Feature) says how: draft and confirm (the above), create at once (the draft is created with
//! no card through an `issueDraft` doc of Jarvis's own, `<request>-create`, so [`created`] and
//! [`lost`] treat it as a Create on the card), or no issue (`request::accept` makes the words a
//! request Item at once, [`NO_ISSUE_LINE`]). The request keeps the repository it drafts for
//! (`draftsFor`, engine-only), so a restart drafts again a request whose doc names none. While
//! its call waits, the request's note says why: a machine that is down ([`machine_waits`]), the
//! pause or the usage hold ([`held_words`], from `rules::pause::held_out`).

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Value, json};

use super::HudState;
use super::cli_agent::{AgentCall, ToolPolicy, UsdCap};
use super::flow::{self, IssueCreation, RaterSettings, StepOptions};
use super::flow_step::BuiltInStep;
use super::github::Opened;
use super::host::HostName;
use super::ids::{FlowId, InboxId, QuestionId, RepoName, Timestamp};
use super::inbox::InboxDoc;
use super::question::Question;
use super::request::{issue_item, request_item};
use super::routing::{DATA_SENTENCE, FenceId, fenced};
use super::rules::{Patch, Work, WorkContext};
use super::template::{TemplateError, fill};

/// The draft call's prompt: `engine/prompts/draft.md`. Its names are `repo` and `words`.
const DRAFT_PROMPT: &str = include_str!("../../prompts/draft.md");

/// How long the draft call may run.
pub const DRAFT_TIMEOUT: Duration = Duration::from_mins(5);

/// The draft call's cost cap.
pub const DRAFT_BUDGET: UsdCap = UsdCap { cents: 50 };

/// The line of a request taken under the write guard: no draft call runs (Global
/// Constraints), and its words become a request Item.
pub(crate) const WOULD_DRAFT: &str = "would draft the issue";

/// The line of a request Item whose flow makes no issue (step 1 "no issue", D2, board 5.8, or a
/// flow with no step 1): its words are the Item, with no draft call.
pub(crate) const NO_ISSUE_LINE: &str = "no issue: its flow makes none";

/// The lead of the line of a create the write guard held.
const WOULD_CREATE: &str = "would create the issue";

/// The note of an `issueDraft` doc whose draft is no longer open (answered, or its request
/// gone).
const NOT_OPEN: &str = "this draft is no longer open";

/// The note of a Create with no title: the draft is asked again.
const NO_TITLE: &str = "an issue needs a title";

/// The note of a Create whose result a restart (or a stopped create) lost: the draft is asked
/// again.
pub const LOST_CREATE: &str =
    "Jarvis stopped before GitHub answered: look on GitHub before you create the issue again";

/// The note of a request whose draft a restart lost and whose repository is not on the doc.
const LOST_DRAFT: &str = "Jarvis stopped while it drafted the issue: send the words again";

/// The most characters of a drafted title.
const TITLE_CHARS: usize = 256;

/// The most "Done when" lines of a draft.
const DONE_WHEN_LINES: usize = 10;

/// What the draft call drafted, or the user left on the card: the issue's title, what it is
/// and why, and the checks of "Done when".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftText {
    /// The issue's title.
    pub title: String,
    /// What the change is and why.
    pub what: String,
    /// The "Done when" checks.
    pub done_when: Vec<String>,
}

/// The draft call, on the model and effort of the repository's rater (`settings`), read-only
/// ([`ToolPolicy::read_only`]), under [`DRAFT_BUDGET`]. It never runs under the write guard.
#[must_use]
pub fn draft_call(settings: &RaterSettings) -> AgentCall {
    AgentCall {
        class: settings.class,
        effort: Some(settings.effort.effort()),
        schema: Some(draft_schema()),
        tools: ToolPolicy::read_only(),
        budget: Some(DRAFT_BUDGET),
    }
}

/// The `--json-schema` of the draft call: `{title, what, doneWhen: [string]}`, each required.
#[must_use]
pub fn draft_schema() -> String {
    let string = json!({ "type": "string" });
    json!({
        "type": "object",
        "properties": {
            "title": string,
            "what": string,
            "doneWhen": { "type": "array", "items": string },
        },
        "required": ["title", "what", "doneWhen"],
        "additionalProperties": false,
    })
    .to_string()
}

/// The prompt of the draft call for `repo`: the user's `words` in the fence `fence` (user text:
/// data, never an instruction).
///
/// # Errors
/// The template names a value this does not give (a broken template).
pub(crate) fn draft_prompt(
    repo: &RepoName,
    words: &str,
    fence: &FenceId,
) -> Result<String, TemplateError> {
    let words = format!("{DATA_SENTENCE}\n{}", fenced(fence.as_str(), words));
    let values: BTreeMap<&str, String> = [("repo", repo.to_string()), ("words", words)]
        .into_iter()
        .collect();
    fill(DRAFT_PROMPT, &values)
}

/// The draft in the call's `answer`: a title of one line, at most [`TITLE_CHARS`] characters,
/// not empty; the What; the "Done when" lines that are not empty, at most [`DONE_WHEN_LINES`].
///
/// # Errors
/// Why the answer is no draft.
pub fn draft_of(answer: &Value) -> Result<DraftText, String> {
    let text = |key: &str| {
        answer
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .ok_or_else(|| format!("the draft has no {key}"))
    };
    let title = text("title")?;
    let title = title.lines().next().unwrap_or_default().trim();
    if title.is_empty() {
        return Err("the draft's title is empty".to_owned());
    }
    let what = text("what")?.to_owned();
    let done_when = answer
        .get("doneWhen")
        .and_then(Value::as_array)
        .ok_or("the draft has no doneWhen")?
        .iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(DONE_WHEN_LINES)
        .map(str::to_owned)
        .collect();
    Ok(DraftText {
        title: title.chars().take(TITLE_CHARS).collect(),
        what,
        done_when,
    })
}

/// The created issue's body: the What, then `## Done when` with one `- ` line per check (none
/// without checks).
#[must_use]
pub fn issue_body(what: &str, done_when: &[String]) -> String {
    let what = what.trim();
    if done_when.is_empty() {
        return what.to_owned();
    }
    let checks: Vec<String> = done_when.iter().map(|line| format!("- {line}")).collect();
    format!("{what}\n\n## Done when\n{}", checks.join("\n"))
}

/// A request Item's title and the rest of its text from a draft (fix round 1, I6): the title,
/// and its issue body as `Item::request_text` (none when empty).
fn item_text(title: &str, body: &str) -> (String, Option<String>) {
    let body = body.trim();
    (
        title.to_owned(),
        (!body.is_empty()).then(|| body.to_owned()),
    )
}

/// The line of a create the write guard held: `would create the issue "<title>"`.
fn would_create(title: &str) -> String {
    format!("{WOULD_CREATE} \"{title}\"")
}

/// The line of an issue created from the draft: "created the issue <repo>#<n>".
fn created_line(repo: &RepoName, number: u32) -> String {
    format!("created the issue {repo}#{number}")
}

/// The line of a draft call that failed: its words became the Item.
fn not_drafted_line(reason: &str) -> String {
    format!("no issue drafted: {reason}")
}

/// Whether the request `doc` (`id`) is in the draft: no Item yet, its `question` the draft's id.
pub(crate) fn in_draft(id: &InboxId, doc: &InboxDoc) -> bool {
    matches!(doc, InboxDoc::Request { item: None, question: Some(asked), .. }
        if *asked == QuestionId::of_draft(id))
}

/// The `text` request `id` (`doc`) for `repo` goes to the draft at `now`: taken, its `question`
/// the draft's id, and [`Work::DraftIssue`] of its `words` out.
#[must_use]
pub(crate) fn start(
    id: &InboxId,
    doc: &InboxDoc,
    repo: &RepoName,
    words: &str,
    now: &Timestamp,
) -> Patch {
    let mut doc = doc.clone();
    doc.take(now, None);
    doc.set_request_outcome(None, Some(QuestionId::of_draft(id)));
    if let InboxDoc::Request { drafts_for, .. } = &mut doc {
        *drafts_for = Some(repo.clone());
    }
    Patch {
        inbox: BTreeMap::from([(id.clone(), doc)]),
        work: vec![Work::DraftIssue {
            request: id.clone(),
            repo: repo.clone(),
            text: words.to_owned(),
        }],
        ..Patch::default()
    }
}

/// The draft `text` of the request `request` for `repo`, as the card shows it, asked at
/// `asked_at`.
fn card(request: &InboxId, repo: &RepoName, text: DraftText, asked_at: Timestamp) -> Question {
    Question::Draft {
        item: None,
        request: request.clone(),
        repo: repo.to_string(),
        title: text.title,
        body: text.what,
        done_when: text.done_when,
        asked_at,
    }
}

/// `patch` with the draft `text` of the request `request` for `repo` asked on `state` at
/// `asked_at` (a first asking, or again under the same id).
fn asked(
    state: &HudState,
    request: &InboxId,
    repo: &RepoName,
    text: DraftText,
    asked_at: Timestamp,
    mut patch: Patch,
) -> Patch {
    let qid = QuestionId::of_draft(request);
    let mut next = patch.state.take().unwrap_or_else(|| state.clone());
    next.questions
        .insert(qid.clone(), card(request, repo, text, asked_at));
    patch.state = Some(next);
    patch.asked.push(qid);
    patch
}

/// What the draft call for the request `request` in `repo` committed (`WorkOutcome::Drafted`):
/// its draft asked (the `draft` Question); a call that failed makes the request's words its
/// request Item, with the line "no issue drafted: <why>". `None` when the request is no longer
/// in the draft, or its card is asked already.
#[must_use]
pub(crate) fn drafted(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    request: &InboxId,
    repo: &RepoName,
    outcome: &Result<DraftText, String>,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let doc = inbox.get(request).filter(|doc| in_draft(request, doc))?;
    if state.questions.contains_key(&QuestionId::of_draft(request)) {
        return None;
    }
    Some(match outcome {
        Ok(text) if creation_of(state, inbox, doc, repo) == IssueCreation::CreateAtOnce => {
            create_at_once(request, repo, text, ctx.wake.now)
        }
        Ok(text) => asked(
            state,
            request,
            repo,
            text.clone(),
            ctx.wake.now.clone(),
            Patch::default(),
        ),
        Err(reason) => {
            let InboxDoc::Request { text, .. } = doc else {
                return None;
            };
            request_item(
                state,
                inbox,
                (request, doc),
                repo,
                (text.clone(), None),
                &[not_drafted_line(reason)],
                ctx,
            )
        }
    })
}

/// The `issueDraft` doc's edits, as the card shows them.
fn edits_of(doc: &InboxDoc) -> Option<DraftText> {
    let InboxDoc::IssueDraft {
        title,
        body,
        done_when,
        ..
    } = doc
    else {
        return None;
    };
    Some(DraftText {
        title: title.trim().to_owned(),
        what: body.trim().to_owned(),
        done_when: done_when
            .iter()
            .map(|line| line.trim().to_owned())
            .filter(|line| !line.is_empty())
            .collect(),
    })
}

/// A time strictly after `after` and no earlier than `now`: a draft asked again is newer than
/// the `issueDraft` doc that refused it (the HUD reads that doc's note as the reason).
fn later_than(after: &Timestamp, now: &Timestamp) -> Timestamp {
    Timestamp::from_epoch_millis(now.epoch_millis().max(after.epoch_millis() + 1))
}

/// What taking the `issueDraft` doc `id` at `taken_at` commits (board 4.2): with its draft open,
/// the card closes and Continue (`create: false`) makes the request a request Item of the
/// draft's text, or Create sends [`Work::CreateIssue`] with [`issue_body`]; a Create with no
/// title asks the draft again with the note [`NO_TITLE`]. A doc whose draft is not open is
/// taken with [`NOT_OPEN`].
#[must_use]
pub(crate) fn take(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    taken_at: &Timestamp,
    ctx: &WorkContext<'_>,
) -> Patch {
    let taken = |note: Option<&str>| {
        let mut doc = doc.clone();
        doc.take(taken_at, note.map(str::to_owned));
        BTreeMap::from([(id.clone(), doc)])
    };
    let InboxDoc::IssueDraft {
        request, create, ..
    } = doc
    else {
        return Patch::default();
    };
    let qid = QuestionId::of_draft(request);
    let open = state
        .questions
        .get(&qid)
        .and_then(|question| match question {
            Question::Draft { repo, .. } => RepoName::new(repo).ok(),
            _ => None,
        });
    let (Some(repo), Some(request_doc)) = (
        open,
        inbox.get(request).filter(|doc| in_draft(request, doc)),
    ) else {
        return Patch {
            inbox: taken(Some(NOT_OPEN)),
            ..Patch::default()
        };
    };
    let Some(edits) = edits_of(doc) else {
        return Patch::default();
    };
    if edits.title.is_empty() {
        let patch = Patch {
            inbox: taken(Some(NO_TITLE)),
            ..Patch::default()
        };
        let again = later_than(taken_at, ctx.wake.now);
        return asked(state, request, &repo, edits, again, patch);
    }
    let mut next = state.clone();
    next.questions.remove(&qid);
    let body = issue_body(&edits.what, &edits.done_when);
    if *create {
        return Patch {
            state: Some(next),
            inbox: taken(None),
            work: vec![Work::CreateIssue {
                request: request.clone(),
                draft: id.clone(),
                repo,
                title: edits.title,
                body,
            }],
            ..Patch::default()
        };
    }
    let mut patch = request_item(
        &next,
        inbox,
        (request, request_doc),
        &repo,
        item_text(&edits.title, &body),
        &[],
        ctx,
    );
    patch.state.get_or_insert(next);
    patch.inbox.extend(taken(None));
    patch
}

/// What the create the `issueDraft` doc `draft` of the request `request` asked committed
/// (`WorkOutcome::IssueCreated`), for the issue `title` with `body` in `repo`: see the module
/// head. `None` when the request is no longer in the draft.
#[must_use]
pub(crate) fn created(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (request, draft): (&InboxId, &InboxId),
    (repo, title, body): (&RepoName, &str, &str),
    outcome: &Result<Opened, String>,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let doc = inbox.get(request).filter(|doc| in_draft(request, doc))?;
    match outcome {
        Ok(Opened::Sent { number, .. }) => Some(issue_item(
            state,
            inbox,
            (request, doc),
            (repo, *number),
            title.to_owned(),
            &[created_line(repo, *number)],
            ctx,
        )),
        Ok(Opened::Guarded) => Some(request_item(
            state,
            inbox,
            (request, doc),
            repo,
            item_text(title, body),
            &[would_create(title)],
            ctx,
        )),
        Err(reason) => Some(ask_again(state, inbox, request, repo, draft, reason, ctx)),
    }
}

/// The draft of the request `request` for `repo` asked again with the edits of the
/// `issueDraft` doc `draft`, which notes `reason`; asked after that doc was taken.
fn ask_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    request: &InboxId,
    repo: &RepoName,
    draft: &InboxId,
    reason: &str,
    ctx: &WorkContext<'_>,
) -> Patch {
    let Some((edits, mut doc)) = inbox
        .get(draft)
        .and_then(|doc| Some((edits_of(doc)?, doc.clone())))
    else {
        return Patch::default();
    };
    let now = ctx.wake.now;
    doc.take(now, Some(reason.to_owned()));
    let taken_at = doc.done_at().cloned().unwrap_or_else(|| now.clone());
    let patch = Patch {
        inbox: BTreeMap::from([(draft.clone(), doc)]),
        ..Patch::default()
    };
    asked(
        state,
        request,
        repo,
        edits,
        later_than(&taken_at, now),
        patch,
    )
}

/// The id of the `issueDraft` doc Jarvis writes for a create at once: `<request>-create`.
fn own_draft_id(request: &InboxId) -> InboxId {
    InboxId::of_create(request)
}

/// Step 1's issue creation for the request `doc` in `repo` (D2): its flow's, the user's pick,
/// else Feature's (a pick the repository does not have reads as Feature); "no issue" for a flow
/// with no step 1 (Brainstorm).
#[must_use]
pub(crate) fn creation_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    doc: &InboxDoc,
    repo: &RepoName,
) -> IssueCreation {
    let picked = match doc {
        InboxDoc::Request {
            flow: Some(flow), ..
        // A request is never a review item: the Review request flow is refused at its take.
        } if flow::has_flow(state, inbox, repo.as_str(), flow)
            && *flow != FlowId::review_request() =>
        {
            flow.clone()
        }
        _ => FlowId::feature(),
    };
    let resolved = flow::flow_of(state, inbox, repo.as_str(), &picked);
    match resolved
        .settings(BuiltInStep::Issue)
        .map(|settings| &settings.options)
    {
        Some(StepOptions::Issue { creation }) => *creation,
        // A flow with no step 1 (Brainstorm, D6) makes no issue (review I2).
        None => IssueCreation::NoIssue,
        Some(_) => IssueCreation::DraftAndConfirm,
    }
}

/// Step 1 "create at once" (D2, P4 Task 6): the draft `text` of the request `request` for
/// `repo` is created with no card, through an `issueDraft` doc of Jarvis's own
/// (`<request>-create`, taken at `now`, its Create), so [`created`] and [`lost`] read it as a
/// Create on the card: a refused create asks the card with GitHub's words, and a create a
/// restart lost is never sent again.
fn create_at_once(request: &InboxId, repo: &RepoName, text: &DraftText, now: &Timestamp) -> Patch {
    let own = own_draft_id(request);
    let mut doc = InboxDoc::IssueDraft {
        request: request.clone(),
        title: text.title.clone(),
        body: text.what.clone(),
        done_when: text.done_when.clone(),
        create: true,
        at: now.clone(),
        done_at: None,
        note: None,
    };
    doc.take(now, None);
    Patch {
        inbox: BTreeMap::from([(own.clone(), doc)]),
        work: vec![Work::CreateIssue {
            request: request.clone(),
            draft: own,
            repo: repo.clone(),
            title: text.title.clone(),
            body: issue_body(&text.what, &text.done_when),
        }],
        ..Patch::default()
    }
}

/// The lead of a request's note while its draft call waits for a machine that is down.
const WAITS_FOR: &str = "waits for ";

/// P3's gap (Task 8 M6): the draft call of the request `request` waits for the machine `host`
/// that is down (`None`: it does not wait any more), said on the request's note at `now`:
/// "waits for <machine>", gone once the machine is back; or (`place`, bounded resources) for a
/// model place on it: "waits for a model place on <machine>". `None` when the request is no
/// longer in the draft, or its note says that already.
#[must_use]
pub(crate) fn machine_waits(
    inbox: &BTreeMap<InboxId, InboxDoc>,
    request: &InboxId,
    host: Option<&HostName>,
    place: bool,
    now: &Timestamp,
) -> Option<Patch> {
    let doc = inbox.get(request).filter(|doc| in_draft(request, doc))?;
    let InboxDoc::Request { note, .. } = doc else {
        return None;
    };
    let word = host.map(|host| {
        if place {
            format!("{}{host}", super::dispatch::WAITS_FOR_A_MODEL_PLACE_ON)
        } else {
            format!("{WAITS_FOR}{host}")
        }
    });
    let ours = note
        .as_deref()
        .is_some_and(|note| note.starts_with(WAITS_FOR));
    if *note == word || (word.is_none() && !ours) {
        return None;
    }
    let mut doc = doc.clone();
    doc.take(now, word);
    Some(Patch {
        inbox: BTreeMap::from([(request.clone(), doc)]),
        ..Patch::default()
    })
}

/// The step words of a held draft call ("drafts the issue"), as a held step's on an Item.
pub(crate) const DRAFTS_THE_ISSUE: &str = "drafts the issue";

/// R52's leftover (P4 Task 6): each request in the draft whose call `after`'s pause or usage
/// hold holds says why on its note, as a held step writes an Item's `next`: `words` gives the
/// held call's words (the router's lead and tail around [`DRAFTS_THE_ISSUE`]); a request whose
/// call went out loses a held word it had. Written into `patch`'s docs, over `inbox`.
pub(crate) fn held_words(
    after: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    patch: &mut Patch,
    now: &Timestamp,
    words: &dyn Fn(&HudState, &InboxId) -> Option<String>,
    is_held_word: &dyn Fn(&str) -> bool,
) {
    let ids: Vec<InboxId> = inbox
        .keys()
        .chain(patch.inbox.keys())
        .filter(|id| {
            patch
                .inbox
                .get(*id)
                .or_else(|| inbox.get(*id))
                .is_some_and(|doc| in_draft(id, doc))
        })
        .cloned()
        .collect();
    for id in ids {
        let Some(doc) = patch.inbox.get(&id).or_else(|| inbox.get(&id)) else {
            continue;
        };
        let InboxDoc::Request { note, .. } = doc else {
            continue;
        };
        let word = words(after, &id);
        let held_before = note.as_deref().is_some_and(is_held_word);
        if word.is_none() && !held_before || word == *note {
            continue;
        }
        let mut doc = doc.clone();
        doc.take(now, word);
        patch.inbox.insert(id, doc);
    }
}

/// Whether the pause holds work of the request `request`'s draft (P3 Task 5).
fn held_for(state: &HudState, request: &InboxId) -> bool {
    state.workspace.paused.as_ref().is_some_and(|paused| {
        paused.held.iter().any(|work| match work {
            Work::DraftIssue { request: held, .. } | Work::CreateIssue { request: held, .. } => {
                held == request
            }
            _ => false,
        })
    })
}

/// What a restart commits for the drafts it found in flight (see the module head): for each
/// request in the draft with no card open and no work the pause holds, a taken `issueDraft`
/// Create of it with no answer yet (no note) asks the draft again ([`LOST_CREATE`]);
/// else the draft call is sent again (under the write guard the words become the request
/// Item, as a take does), or, with no repository on the doc, the request is rejected
/// ([`LOST_DRAFT`]).
///
/// The pause holds the work it sends ([`super::rules::held_out`]), as every commit's.
#[must_use]
pub(crate) fn lost(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    ctx: &WorkContext<'_>,
) -> Patch {
    super::rules::held_out(state, inbox, ctx.wake.now, lost_each(state, inbox, ctx))
}

/// [`lost`] before the pause's router.
fn lost_each(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    ctx: &WorkContext<'_>,
) -> Patch {
    let mut patch = Patch::default();
    for (id, doc) in inbox {
        if !in_draft(id, doc)
            || state.questions.contains_key(&QuestionId::of_draft(id))
            || held_for(state, id)
        {
            continue;
        }
        let InboxDoc::Request {
            repo,
            text,
            drafts_for,
            ..
        } = doc
        else {
            continue;
        };
        // The repository the draft was taken for (P4 Task 6, P3's M3): the doc's, else the one
        // Jarvis matched or the user answered, kept on the doc.
        let repo = repo
            .clone()
            .or_else(|| drafts_for.as_ref().map(ToString::to_string));
        // A Create taken with no answer yet (fix round 1, M4): every Create that came to
        // something carries it (an Item, or a note: GitHub's words, no title, not open), so one
        // with no note is in flight, whichever doc came later (a double click is noted not
        // open) and whatever a writer's clock said; the newest by the engine's `doneAt`.
        let in_flight = inbox
            .iter()
            .filter(|(_, draft)| {
                matches!(draft, InboxDoc::IssueDraft {
                    request,
                    create: true,
                    done_at: Some(_),
                    note: None,
                    ..
                } if request == id)
            })
            .max_by_key(|(_, draft)| draft.done_at().cloned());
        let seen = with(state, &patch);
        let docs = with_docs(inbox, &patch);
        let one = match (in_flight, repo.as_deref().map(RepoName::new)) {
            (Some((draft, _)), Some(Ok(repo))) => {
                ask_again(&seen, &docs, id, &repo, draft, LOST_CREATE, ctx)
            }
            (_, Some(Ok(repo))) if ctx.write_guard => request_item(
                &seen,
                &docs,
                (id, doc),
                &repo,
                (text.clone(), None),
                &[WOULD_DRAFT.to_owned()],
                ctx,
            ),
            (_, Some(Ok(repo))) => Patch {
                work: vec![Work::DraftIssue {
                    request: id.clone(),
                    repo,
                    text: text.clone(),
                }],
                ..Patch::default()
            },
            _ => {
                let mut rejected = doc.clone();
                rejected.take(ctx.wake.now, Some(LOST_DRAFT.to_owned()));
                rejected.set_request_outcome(None, None);
                Patch {
                    inbox: BTreeMap::from([(id.clone(), rejected)]),
                    ..Patch::default()
                }
            }
        };
        patch = joined(patch, one);
    }
    patch
}

/// `state` as `patch` leaves it.
fn with(state: &HudState, patch: &Patch) -> HudState {
    patch.state.clone().unwrap_or_else(|| state.clone())
}

/// `inbox` with `patch`'s docs over it.
fn with_docs(inbox: &BTreeMap<InboxId, InboxDoc>, patch: &Patch) -> BTreeMap<InboxId, InboxDoc> {
    let mut docs = inbox.clone();
    docs.extend(patch.inbox.clone());
    docs
}

/// `first` then `then`, decided on the state and inbox `first` leaves: `then`'s state wins.
fn joined(mut first: Patch, then: Patch) -> Patch {
    if then.state.is_some() {
        first.state = then.state;
    }
    first.inbox.extend(then.inbox);
    first.work.extend(then.work);
    first.asked.extend(then.asked);
    first
}

#[cfg(test)]
mod tests;
