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
//!
//! A taken-over PR's Issue step (the Review desk, Task 18c, [`take_over_step`]) is a second
//! path beside the request's, keyed by the review item, never making an Item: at the read that
//! starts its Worker, once per take over (`TakeOver.issueStep`, engine-only), its creation
//! option decides. No issue: nothing. Create at once: [`Work::CreateTakeOverIssue`] goes out
//! beside the start. Draft and confirm: the card [`QuestionId::of_take_over_draft`], whose
//! `request` is `take-over-<item>`, so the HUD's `issueDraft` doc reaches [`take`] as a
//! request's does; the Worker waits for its answer, which reads the PR again to start it at the
//! head taken over. The draft is the engine's own text ([`take_over_text`]), no call. Its
//! outcome ([`take_over_created`]) stores the number in `TakeOver.issue`; a refusal is a line
//! and asks nothing, as the Worker already runs; a create a restart cut off is never sent
//! again ([`TAKE_OVER_LOST_CREATE`], from [`lost`]). The outcome reaches only the take over
//! that sent it (`TakeOver.at`), and an answer only a take over that still waits on its card;
//! a request may not take the `take-over-` name ([`request_refusal`]).

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Value, json};

use super::HudState;
use super::cli_agent::{AgentCall, ToolPolicy, UsdCap};
use super::flow::{self, IssueCreation, RaterSettings, StepOptions};
use super::flow_step::BuiltInStep;
use super::github::Opened;
use super::host::HostName;
use super::ids::{FlowId, InboxId, ItemId, QuestionId, RepoName, Timestamp};
use super::inbox::InboxDoc;
use super::item::Item;
use super::pr_facts::PrFacts;
use super::question::Question;
use super::request::{issue_item, request_item};
use super::review_items::IssueStep;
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
    if let Some(item) = take_over_of(state, request) {
        let item = item.clone();
        return take_over_answer(state, (id, doc), (&item, &qid), taken_at, ctx.wake.now);
    }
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
    let take_overs = take_overs_lost(state, ctx.wake.now);
    let each = lost_each(&with(state, &take_overs), inbox, ctx);
    super::rules::held_out(state, inbox, ctx.wake.now, joined(take_overs, each))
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

/// The line of a take over's create that a restart cut off: never sent again, as a request's
/// is not ([`LOST_CREATE`]); its Worker goes on.
pub(crate) const TAKE_OVER_LOST_CREATE: &str =
    "the issue create was lost: check GitHub before you create it again";

/// The start of the `request` a taken-over PR's draft card names (`InboxId::of_take_over`).
pub(crate) const TAKE_OVER_PREFIX: &str = "take-over-";

/// What a taken-over item waits for while its draft card is open.
pub(crate) const ASKS_THE_ISSUE: &str = "waits for your issue draft before its Worker starts";

/// The line of a draft card the user answered with no issue.
const NO_ISSUE_TAKEN: &str = "no issue: you went on without one";

/// The line of a take over's create GitHub refused: `no issue created: <why>`.
fn not_created_line(reason: &str) -> String {
    format!("no issue created: {reason}")
}

/// The issue a take over of PR #`number` titled `title` drafts, from the read `facts`: the
/// engine's own text, no `claude -p` call, as the task is always the same. It names no bot: the
/// PR's title is the bot's, and the user edits the card.
#[must_use]
pub(crate) fn take_over_text(number: u32, title: &str, facts: &PrFacts) -> DraftText {
    let mut what = format!("Make the checks of PR #{number} pass.");
    let failing: Vec<&str> = facts
        .failing_checks
        .iter()
        .map(|check| check.name.as_str())
        .collect();
    if !failing.is_empty() {
        what = format!("{what}\n\nFailing checks: {}.", failing.join(", "));
    }
    DraftText {
        title: title.to_owned(),
        what,
        done_when: vec![format!("The checks of PR #{number} pass.")],
    }
}

/// How the Issue step of taken-over review item `id` makes its issue: its creation option,
/// or none when its verdict skips it (switched off, or a flow without it).
fn take_over_creation(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
) -> IssueCreation {
    if flow::step_verdict(state, inbox, (Some(id), item), BuiltInStep::Issue, None)
        .skipped()
        .is_some()
    {
        return IssueCreation::NoIssue;
    }
    match flow::of_item(state, inbox, item)
        .settings(BuiltInStep::Issue)
        .map(|settings| &settings.options)
    {
        Some(StepOptions::Issue { creation }) => *creation,
        _ => IssueCreation::NoIssue,
    }
}

/// What the take over's Issue step lets its Worker do at a read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TakeOverStep {
    /// The Worker starts, beside this create (create at once).
    Starts(Option<Work>),
    /// The Worker waits for the draft card's answer; the card, when this read asked it.
    Waits(Option<QuestionId>),
}

/// The Issue step of taken-over review item `id` in `state`, at the read `facts` that would
/// start its Worker at `now` (Task 18c): by its creation option, once per take over, never an
/// Item. No issue: nothing. Create at once: the create goes out with the start, which does not
/// wait for it. Draft and confirm: the card [`QuestionId::of_take_over_draft`] is asked and
/// the Worker waits for its answer ([`take`]); a read while it is open starts nothing.
pub(crate) fn take_over_step(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    facts: &PrFacts,
    now: &Timestamp,
) -> TakeOverStep {
    let card = QuestionId::of_take_over_draft(id);
    let Some(item) = state.items.get(id) else {
        return TakeOverStep::Starts(None);
    };
    let Some(step) = issue_step_of(item) else {
        return TakeOverStep::Starts(None);
    };
    match step {
        IssueStep::Asked if state.questions.contains_key(&card) => {
            return TakeOverStep::Waits(None);
        }
        IssueStep::NotRun => {}
        IssueStep::Asked | IssueStep::Creating | IssueStep::Ran => {
            return TakeOverStep::Starts(None);
        }
    }
    let Some(take_over_at) = taken_at_of(item) else {
        return TakeOverStep::Starts(None);
    };
    let creation = take_over_creation(state, inbox, id, item);
    let Some(number) = item.pr_key(id).map(|key| key.number) else {
        return TakeOverStep::Starts(None);
    };
    let Ok(repo) = RepoName::new(&item.repo) else {
        return TakeOverStep::Starts(None);
    };
    let text = take_over_text(number, &item.title, facts);
    let Some(item) = state.items.get_mut(id) else {
        return TakeOverStep::Starts(None);
    };
    match creation {
        IssueCreation::NoIssue => {
            set_issue_step(item, IssueStep::Ran);
            TakeOverStep::Starts(None)
        }
        IssueCreation::CreateAtOnce => {
            set_issue_step(item, IssueStep::Creating);
            TakeOverStep::Starts(Some(Work::CreateTakeOverIssue {
                item: id.clone(),
                taken_at: take_over_at,
                body: issue_body(&text.what, &text.done_when),
                repo,
                title: text.title,
            }))
        }
        IssueCreation::DraftAndConfirm => {
            set_issue_step(item, IssueStep::Asked);
            item.next = Some(ASKS_THE_ISSUE.to_owned());
            let question = Question::Draft {
                item: Some(id.clone()),
                request: InboxId::of_take_over(id),
                repo: repo.to_string(),
                title: text.title,
                body: text.what,
                done_when: text.done_when,
                asked_at: now.clone(),
            };
            state.questions.insert(card.clone(), question);
            TakeOverStep::Waits(Some(card))
        }
    }
}

/// When `item`'s take over was taken: what binds its create's outcome to it.
fn taken_at_of(item: &Item) -> Option<Timestamp> {
    Some(
        item.requested_review
            .as_ref()?
            .taken_over
            .as_ref()?
            .at
            .clone(),
    )
}

/// Where taken-over `item`'s Issue step stands; none when it is not taken over.
fn issue_step_of(item: &Item) -> Option<IssueStep> {
    Some(
        item.requested_review
            .as_ref()?
            .taken_over
            .as_ref()?
            .issue_step,
    )
}

fn set_issue_step(item: &mut Item, step: IssueStep) {
    if let Some(taken) = item
        .requested_review
        .as_mut()
        .and_then(|review| review.taken_over.as_mut())
    {
        taken.issue_step = step;
    }
}

/// The taken-over review item whose open draft card `request` names, when it does.
fn take_over_of<'a>(state: &'a HudState, request: &InboxId) -> Option<&'a ItemId> {
    match state.questions.get(&QuestionId::of_draft(request))? {
        Question::Draft {
            item: Some(item), ..
        } => Some(item),
        _ => None,
    }
}

/// Whether the `issueDraft` doc `doc` answers a taken-over review item's open draft card: it
/// is decided where that item is, not on the loose group's view.
#[must_use]
pub(crate) fn answers_a_take_over(state: &HudState, doc: &InboxDoc) -> Option<QuestionId> {
    let InboxDoc::IssueDraft { request, .. } = doc else {
        return None;
    };
    take_over_of(state, request).map(|_| QuestionId::of_draft(request))
}

/// The user's answer `doc` (`id`, taken at `taken_at`) on taken-over review item `item`'s draft
/// card (`card`): the card closes, Create sends [`Work::CreateTakeOverIssue`], and either way
/// the PR is read again, whose read starts the Worker at the head taken over, checked again
/// (`take_over::at_read`). A Create with no title asks the card again, as on a request's.
fn take_over_answer(
    state: &HudState,
    (id, doc): (&InboxId, &InboxDoc),
    (item_id, card): (&ItemId, &QuestionId),
    taken_at: &Timestamp,
    now: &Timestamp,
) -> Patch {
    let taken = |note: Option<&str>| {
        let mut doc = doc.clone();
        doc.take(taken_at, note.map(str::to_owned));
        BTreeMap::from([(id.clone(), doc)])
    };
    let (Some(edits), InboxDoc::IssueDraft { create, .. }) = (edits_of(doc), doc) else {
        return Patch::default();
    };
    let mut next = state.clone();
    let waits = next.items.get(item_id).is_some_and(|item| {
        issue_step_of(item) == Some(IssueStep::Asked) && !super::clean_up::ended(item)
    });
    if !waits {
        // A card some end left open: its answer would create an issue and start a Worker for
        // a take over that is over.
        next.questions.remove(card);
        return Patch {
            state: Some(next),
            inbox: taken(Some(NOT_OPEN)),
            ..Patch::default()
        };
    }
    let Some(Question::Draft { repo, .. }) = next.questions.get(card) else {
        return Patch::default();
    };
    let Ok(repo) = RepoName::new(repo) else {
        return Patch::default();
    };
    if *create && edits.title.is_empty() {
        if let Some(Question::Draft {
            title,
            body,
            done_when,
            asked_at,
            ..
        }) = next.questions.get_mut(card)
        {
            title.clone_from(&edits.title);
            body.clone_from(&edits.what);
            done_when.clone_from(&edits.done_when);
            *asked_at = later_than(taken_at, now);
        }
        return Patch {
            state: Some(next),
            inbox: taken(Some(NO_TITLE)),
            asked: vec![card.clone()],
            ..Patch::default()
        };
    }
    next.questions.remove(card);
    let Some(item) = next.items.get_mut(item_id) else {
        return Patch::default();
    };
    let mut work = Vec::new();
    if *create {
        set_issue_step(item, IssueStep::Creating);
        let Some(take_over_at) = taken_at_of(item) else {
            return Patch::default();
        };
        work.push(Work::CreateTakeOverIssue {
            item: item_id.clone(),
            taken_at: take_over_at,
            repo,
            body: issue_body(&edits.what, &edits.done_when),
            title: edits.title,
        });
    } else {
        set_issue_step(item, IssueStep::Ran);
        item.add_line(now, NO_ISSUE_TAKEN.to_owned());
    }
    work.extend(super::take_over::again(item_id, item).unwrap_or_default());
    Patch {
        state: Some(next),
        inbox: taken(None),
        work,
        ..Patch::default()
    }
}

/// What the create of taken-over review item `item`'s issue `title` in `repo`, for its take
/// over taken at `taken_at`, committed (`WorkOutcome::TakeOverIssueCreated`): the number in
/// `TakeOver.issue` with the line "created the issue <repo>#<n>"; under the write guard "would
/// create the issue" and no number; a refusal its line. Its Worker went on beside it, so
/// nothing is asked again, and no Item is made in any case. An outcome of a take over that is
/// no longer the item's (dropped, perhaps taken over again), or that no longer waits for it,
/// only writes its line, "for an earlier take over": it must not give a later take over a
/// number or end its Issue step. None when the item is gone.
#[must_use]
pub(crate) fn take_over_created(
    state: &HudState,
    (item_id, taken_at): (&ItemId, &Timestamp),
    (repo, title): (&RepoName, &str),
    outcome: &Result<Opened, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let mut next = state.clone();
    let item = next.items.get_mut(item_id)?;
    let line = match outcome {
        Ok(Opened::Sent { number, .. }) => created_line(repo, *number),
        Ok(Opened::Guarded) => would_create(title),
        Err(reason) => not_created_line(reason),
    };
    let ours = item
        .requested_review
        .as_mut()
        .and_then(|review| review.taken_over.as_mut())
        .filter(|taken| taken.at == *taken_at && taken.issue_step == IssueStep::Creating);
    match ours {
        Some(taken) => {
            taken.issue_step = IssueStep::Ran;
            if let Ok(Opened::Sent { number, .. }) = outcome {
                taken.issue = Some(*number);
            }
            item.add_line(now, line);
        }
        None => item.add_line(now, format!("{line} {FOR_AN_EARLIER_TAKE_OVER}")),
    }
    Some(Patch {
        state: Some(next),
        ..Patch::default()
    })
}

/// The tail of the line of a create whose take over is no longer the item's.
const FOR_AN_EARLIER_TAKE_OVER: &str = "for an earlier take over";

/// The note of a request doc whose id takes the name a taken-over PR's draft card answers to.
pub(crate) const TAKE_OVER_NAME: &str =
    "a request's id may not start with take-over-: that name is a taken-over PR's issue draft";

/// Why the request doc `id` (`doc`) is refused before it is stored: its draft card would take
/// a taken-over PR's card's name, and the answer to one would reach the other.
#[must_use]
pub(crate) fn request_refusal(id: &InboxId, doc: &InboxDoc) -> Option<String> {
    (matches!(doc, InboxDoc::Request { .. }) && id.as_str().starts_with(TAKE_OVER_PREFIX))
        .then(|| TAKE_OVER_NAME.to_owned())
}

/// What a restart commits for the take overs whose create it cut off: each is never sent again
/// (a real issue may exist), its line says so, and its Worker goes on. A create the pause or the
/// usage hold still holds has not left: it is not lost.
fn take_overs_lost(state: &HudState, now: &Timestamp) -> Patch {
    let mut next = state.clone();
    for (id, item) in &mut next.items {
        if issue_step_of(item) != Some(IssueStep::Creating) || create_held(state, id) {
            continue;
        }
        set_issue_step(item, IssueStep::Ran);
        item.add_line(now, TAKE_OVER_LOST_CREATE.to_owned());
    }
    Patch {
        state: (next != *state).then_some(next),
        ..Patch::default()
    }
}

/// Whether the pause or the usage hold holds the create of review item `id`'s issue.
fn create_held(state: &HudState, id: &ItemId) -> bool {
    let paused = state
        .workspace
        .paused
        .as_ref()
        .map(|paused| paused.held.as_slice())
        .unwrap_or_default();
    paused
        .iter()
        .chain(&state.workspace.usage_held.held)
        .any(|work| matches!(work, Work::CreateTakeOverIssue { item, .. } if item == id))
}

#[cfg(test)]
mod tests;
