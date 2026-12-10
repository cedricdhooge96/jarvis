//! Requests from the HUD's add dialog (spec §3, Requests; D10, D15):
//! an `issue` or `text` request becomes an Item of the live Run and is rated, or asks "Which
//! repository is this request for?", or is rejected with a note.
//!
//! A request waits, untaken, while no Run is live or the live Run's Board commit has not
//! landed (the state is the Run before's then); the actor takes it again once that commit
//! lands. An `issue` request stays untaken while its issue is read (`Work::ReadRequest`):
//! a done doc with neither `item` nor `question` reads as rejected on the HUD, and a restart
//! reads it again. A request asked about is done, with its `question`, and carries on once
//! that Question's answer is taken (`continue_request`), also after a restart.
//!
//! A `text` request for a repository goes to the issue draft (D12, board 4.2,
//! `issue_draft`): its `question` is the draft's id (`<request id>-draft`) from then on, and
//! the draft makes its Item ([`request_item`] or [`issue_item`]); a request whose flow's step 1
//! makes no issue (D2, P4 Task 6) is its request Item at once. The flow the user picked (a
//! request's `flow`, an `addWork` link's `flows` entry) is its Item's, the user's pick
//! (`flow::pick`); with none, the rating proposes one. Under the write guard no
//! draft call runs: the words become a request Item at once, with the line "would draft the
//! issue".

use std::cmp::Reverse;
use std::collections::BTreeMap;

// `regex!` hides an `expect` on its literal; it cannot fire: each literal compiles on the
// first case of `issue_ref_reads_hash_n_owner_repo_n_and_a_url`.
use regex::regex;

use super::HudState;
use super::answers::answers;
use super::asked::next_question_id;
use super::board::{CloneCandidate, IssueKey, Row, item_of};
use super::carry::{FROM_THE_HUD, to_rate};
use super::flow::IssueCreation;
use super::ids::{FlowId, InboxId, ItemId, QuestionId, RepoName, Timestamp};
use super::inbox::{InboxDoc, RequestType};
use super::issue_draft::{self, NO_ISSUE_LINE, WOULD_DRAFT};
use super::item::{Class, History, Item, ItemNumber};
use super::park::parked;
use super::question::Question;
use super::rules::{BoardCommit, Patch, Taking, Work, WorkContext};
use super::scope::scope_targets;
use super::start_card::gate_prefix;
use super::workspace::Source;

/// The "Which repository?" choice.
const WHICH_REPOSITORY: &str = "Which repository is this request for?";

/// A request Item's first history line (Ruling B8: no `hh:mm`, the HUD prints the key's time).
const REQUESTED: &str = "Requested from the HUD";

/// A request Item's `type`.
const REQUEST_TYPE: &str = "Request";

/// The note of an `issue` request whose text names no issue. It does not quote the text.
const NOT_AN_ISSUE: &str = "not an issue: write #n, owner/repo#n or an issue URL";

/// The note of a "Which repository?" answer that names no repository (free text).
const NOT_A_REPOSITORY: &str = "not a repository: answer with one of the options, owner/name";

/// The note of a `text` request for a repository no machine holds a clone of (P5-R38): its
/// issue draft reads the clone; an issue of it, added by its link, makes Jarvis clone it.
#[must_use]
fn no_clone_note(repo: &str) -> String {
    format!(
        "no machine holds a clone of {repo} yet: add one of its issues by its link, and Jarvis clones it"
    )
}

/// The note of a request that names no repository while no machine holds any clone (P5-R38,
/// after Skip on the Repositories screen).
const NO_REPOSITORY_YET: &str =
    "no repository is connected yet: name it in the request as owner/name";

/// The note of an `issue` request for a closed issue.
#[must_use]
fn closed_note(key: &IssueKey) -> String {
    format!("{key} is closed")
}

/// The note of an `issue` request for an issue that is an Item already.
#[must_use]
fn already_note(item: &ItemId) -> String {
    format!("already an Item: {item}")
}

/// The `<k>` of a request-born Item, whose `n` is `req-<k>`: a typed value, never the text.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(try_from = "u32", into = "u32")]
pub struct RequestNumber(u32);

/// A stored number is read through the same check as [`RequestNumber::of`] (a held `Work`, P3
/// Task 5): `req-0` is no request.
impl TryFrom<u32> for RequestNumber {
    type Error = String;

    fn try_from(k: u32) -> Result<Self, Self::Error> {
        (k > 0)
            .then_some(Self(k))
            .ok_or_else(|| "a request number is 1 or more".to_owned())
    }
}

impl From<RequestNumber> for u32 {
    fn from(number: RequestNumber) -> Self {
        number.0
    }
}

impl RequestNumber {
    /// The number of `n` when it is `req-<k>`, `<k>` all digits and at least 1.
    #[must_use]
    pub(crate) fn of(n: &ItemNumber) -> Option<Self> {
        let ItemNumber::Text(text) = n else {
            return None;
        };
        let k = text.strip_prefix("req-")?;
        if k.is_empty() || !k.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        k.parse().ok().filter(|k| *k > 0).map(Self)
    }

    /// The `<k>`.
    #[must_use]
    fn k(self) -> u32 {
        self.0
    }
}

impl From<RequestNumber> for ItemNumber {
    fn from(number: RequestNumber) -> Self {
        Self::Text(format!("req-{}", number.0))
    }
}

/// What a request's text names of the clones (D15).
#[derive(Debug, Clone, PartialEq, Eq)]
enum RepoMatch {
    /// Exactly one repository.
    One(RepoName),
    /// None.
    None,
    /// More than one, each once, in clone order.
    Several(Vec<RepoName>),
}

/// An issue a request names: `#n`, `owner/repo#n` or an issue URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IssueRef {
    /// The repository the text names; none for a bare `#n`.
    pub repo: Option<RepoName>,
    /// The issue number.
    pub n: u32,
}

/// The repository `text` names among `clones` (D15): each clone's `owner/name` found in the
/// text, ignoring ASCII case; else each clone's `name` and folder name found as a whole word.
/// A word is a run of `[A-Za-z0-9._-]`, so `api` matches "the api times out" and never
/// "apis", "rapid" or "api-gateway"; a word's trailing dots end a sentence, not the word
/// ("the api." names `api`, "api.v2" does not). Two hosts' clones of one repository are one.
#[must_use]
fn match_repo(text: &str, clones: &[CloneCandidate]) -> RepoMatch {
    let text = text.to_ascii_lowercase();
    let full: Vec<&RepoName> = named(clones, |clone| {
        has_word(&text, &clone.repo.as_str().to_ascii_lowercase())
    });
    let found = if full.is_empty() {
        named(clones, |clone| {
            let name = clone.repo.name().to_ascii_lowercase();
            has_word(&text, &name) || has_word(&text, &clone.folder.to_ascii_lowercase())
        })
    } else {
        full
    };
    match found.as_slice() {
        [] => RepoMatch::None,
        [one] => RepoMatch::One((*one).clone()),
        several => RepoMatch::Several(several.iter().map(|repo| (*repo).clone()).collect()),
    }
}

/// The repositories of the `clones` that `names` says the text names, each once, in order.
fn named(clones: &[CloneCandidate], names: impl Fn(&CloneCandidate) -> bool) -> Vec<&RepoName> {
    let mut found: Vec<&RepoName> = Vec::new();
    for clone in clones.iter().filter(|clone| names(clone)) {
        if !found.contains(&&clone.repo) {
            found.push(&clone.repo);
        }
    }
    found
}

/// A character of a word: what a repository's name is made of.
fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')
}

/// Whether `text` holds `word` as a whole word (see [`match_repo`]); both lower case.
fn has_word(text: &str, word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    text.match_indices(word).any(|(start, _)| {
        let before = text[..start].chars().next_back();
        let after = text[start + word.len()..]
            .trim_start_matches('.')
            .chars()
            .next();
        !before.is_some_and(is_word) && !after.is_some_and(is_word)
    })
}

/// How many repositories a "Which repository?" choice offers at most.
const MAX_CANDIDATES: usize = 5;

/// The repositories a "Which repository?" choice offers: each clone's once, the scope's
/// repositories first (those it names, and those of its board Items: a project's), then the ones
/// with the most Items of `state`, else in clone order; at most [`MAX_CANDIDATES`].
#[must_use]
fn candidates(scope: &Source, state: &HudState, clones: &[CloneCandidate]) -> Vec<RepoName> {
    let in_scope = repositories_of(scope, state);
    let items = |repo: &RepoName| {
        state
            .items
            .values()
            .filter(|item| repo.as_str().eq_ignore_ascii_case(&item.repo))
            .count()
    };
    let mut repos: Vec<RepoName> = named(clones, |_| true).into_iter().cloned().collect();
    repos.sort_by_key(|repo| (!in_scope.contains(repo), Reverse(items(repo))));
    repos.truncate(MAX_CANDIDATES);
    repos
}

/// The repositories of the live batch's source: those its source names, and those of the
/// Items its reads found (`source: "board"`, a project's repositories). Not the batch's
/// `repos`, which an accepted request extends with its own repository (Ruling B-T12d).
fn scope_repositories(state: &HudState) -> Vec<RepoName> {
    state
        .workspace
        .last()
        .map(|batch| repositories_of(&batch.source, state))
        .unwrap_or_default()
}

/// The repositories `scope` names and those of `state`'s board Items, each once, in order.
fn repositories_of(scope: &Source, state: &HudState) -> Vec<RepoName> {
    let named = scope_targets(scope)
        .into_iter()
        .filter_map(|target| RepoName::new(target).ok());
    let read = state
        .items
        .values()
        .filter(|item| item.source != FROM_THE_HUD)
        .filter_map(Item::repo_name);
    let mut repos: Vec<RepoName> = Vec::new();
    for repo in named.chain(read) {
        if !repos.contains(&repo) {
            repos.push(repo);
        }
    }
    repos
}

/// The issue `text` names: `#n`, `owner/repo#n`, or a GitHub issue URL (with or without
/// `https://`, a trailing `/`, a query or an anchor); the whole text, trimmed. `n` is at least
/// 1, and a repository the text names must be a [`RepoName`].
#[must_use]
pub(crate) fn issue_ref(text: &str) -> Option<IssueRef> {
    let text = text.trim();
    let short = regex!(r"^(?:([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+))?#([0-9]+)$");
    let url = regex!(
        r"^(?:https?://)?(?:www\.)?(?i:github\.com)/([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)/issues/([0-9]+)(?:[/?#].*)?$"
    );
    let found = short.captures(text).or_else(|| url.captures(text))?;
    let repo = match found.get(1) {
        Some(repo) => Some(RepoName::new(repo.as_str()).ok()?),
        None => None,
    };
    let n = found[2].parse::<u32>().ok().filter(|n| *n > 0)?;
    Some(IssueRef { repo, n })
}

/// What taking the `request` doc `id` does (see the module's doc); `None` while it waits,
/// and for a request that is done: accepted, rejected, or asked and not answered yet.
///
/// An untaken request, while a Run is live and its Board commit landed: an `issue` request
/// takes its repository from its text (`issue_ref`), else the doc's `repo`, else the Run's
/// only repository, else it asks; a `text` request takes the doc's `repo`, else
/// [`match_repo`] over `ctx.clones`, and asks for [`RepoMatch::None`] or
/// [`RepoMatch::Several`]. Asking is the `choice` [`WHICH_REPOSITORY`] (`run-<k>`, no Item,
/// `repo: ""`, the request's inbox id as its evidence, the [`candidates`] as its options),
/// and the doc gets `doneAt` and `question`. Then [`accept`]. A request done with its
/// Question, which an answer doc taken answers, carries on with that answer
/// ([`continue_request`]): the actor takes it again after a restart's Board commit.
#[must_use]
pub(crate) fn take_request(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let InboxDoc::Request {
        request,
        repo,
        text,
        item: None,
        question,
        done_at,
        ..
    } = doc
    else {
        return None;
    };
    if state.workspace.live().is_none() || board == BoardCommit::Awaited {
        return None;
    }
    if done_at.is_some() {
        let asked = question.as_ref()?;
        // In the issue draft (board 4.2): the draft call, its card or the issue's create is
        // under way, and `issue_draft` carries it on, never a second take (a paid call).
        if *asked == QuestionId::of_draft(id) {
            return None;
        }
        // A Question that is gone (a new Run's board drops one with no Item, Ruling B-T12a)
        // is asked again below, under a new id; an answer to the old one is superseded.
        if let Some(question) = state.questions.get(asked) {
            let answer = inbox.values().find_map(|answer| match answer {
                InboxDoc::Answer {
                    answer: text,
                    clarify: false,
                    done_at: Some(_),
                    ..
                } if answers(answer, asked, question) => Some(text.as_str()),
                _ => None,
            })?;
            return Some(Taking::Taken(continue_request(
                state, inbox, id, doc, answer, ctx,
            )));
        }
    }
    let named = repo.as_deref().and_then(|repo| RepoName::new(repo).ok());
    let chosen = match request {
        RequestType::Issue => {
            let Some(reference) = issue_ref(text) else {
                return Some(Taking::Taken(rejected(id, doc, ctx.wake.now, NOT_AN_ISSUE)));
            };
            let scope = scope_repositories(state);
            let only = match scope.as_slice() {
                [only] => Some(only.clone()),
                _ => None,
            };
            reference.repo.or(named).or(only)
        }
        RequestType::Text => named.or_else(|| match match_repo(text, ctx.clones) {
            RepoMatch::One(repo) => Some(repo),
            RepoMatch::None | RepoMatch::Several(_) => None,
        }),
    };
    Some(Taking::Taken(match chosen {
        Some(repo) => accept(state, inbox, id, doc, &repo, ctx),
        None => ask(state, inbox, id, doc, ctx),
    }))
}

/// What a request for `repo` comes to: a `text` one rejected when no machine holds a clone of
/// `repo` ([`no_clone_note`]; an `issue` one is read, and its Item waits for its clone, P5-R38); an `issue` request whose issue is an Item already is rejected
/// ([`already_note`]), else its issue is read (`Work::ReadRequest`), the doc left as it is;
/// a `text` request goes to the issue draft (`issue_draft::start`), or under the write guard
/// becomes the Item `<owner>-<name>-req-<k>` ([`request_item`]).
fn accept(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    repo: &RepoName,
    ctx: &WorkContext<'_>,
) -> Patch {
    let now = ctx.wake.now;
    let InboxDoc::Request { request, text, .. } = doc else {
        return Patch::default();
    };
    // P5-R38: an `issue` request is read whatever the clones: its Item waits for its clone,
    // which its Tie makes. A `text` request's draft call reads the clone.
    if *request == RequestType::Text && !ctx.clones.iter().any(|clone| clone.repo == *repo) {
        return rejected(id, doc, now, &no_clone_note(repo.as_str()));
    }
    match request {
        RequestType::Issue => {
            let Some(reference) = issue_ref(text) else {
                return rejected(id, doc, now, NOT_AN_ISSUE);
            };
            if let Some(known) = known_item(state, &ItemId::of_issue(repo, reference.n)) {
                return rejected(id, doc, now, &already_note(known));
            }
            let key = IssueKey {
                repo: repo.clone(),
                number: reference.n,
            };
            Patch {
                work: vec![Work::ReadRequest {
                    request: id.clone(),
                    key,
                    hold: None,
                }],
                ..Patch::default()
            }
        }
        // Words whose flow's step 1 makes no issue (D2, P4 Task 6: Quick task, or Feature set
        // so): the words are the request Item at once, with no draft call.
        RequestType::Text
            if issue_draft::creation_of(state, inbox, doc, repo) == IssueCreation::NoIssue =>
        {
            request_item(
                state,
                inbox,
                (id, doc),
                repo,
                (text.clone(), None),
                &[NO_ISSUE_LINE.to_owned()],
                ctx,
            )
        }
        // Words (D12): Jarvis drafts an issue from them and asks its draft card (or creates it
        // at once, as its flow's step 1 says); under the write guard no draft call runs, and the
        // words become a request Item as before.
        RequestType::Text if ctx.write_guard => request_item(
            state,
            inbox,
            (id, doc),
            repo,
            (text.clone(), None),
            &[WOULD_DRAFT.to_owned()],
            ctx,
        ),
        RequestType::Text => issue_draft::start(id, doc, repo, text, now),
    }
}

/// A new Item of `repo` that is no issue's, titled `title`: loose, `todo`, from the HUD.
fn new_item(n: ItemNumber, repo: &RepoName, title: String, item_type: Option<String>) -> Item {
    Item {
        n,
        // Request-born work is loose (user-flow P3).
        batch: None,
        start_on: None,
        repo: repo.as_str().to_owned(),
        title,
        item_type,
        source: FROM_THE_HUD.to_owned(),
        class: Class::Todo,
        tier: None,
        flow: None,
        flow_proposed: None,
        flow_run: None,
        branch: None,
        own_done: Vec::new(),
        own_runs: Vec::new(),
        research: None,
        brainstorm: None,
        no_code: None,
        tokens: super::token_use::TokenUse::default(),
        step_ask: None,
        granted_steps: Vec::new(),
        retried_steps: Vec::new(),
        rated_at: None,
        rated_hash: None,
        rating: None,
        class_before_hold: None,
        cherry_pick_of: None,
        merged_head: None,
        checked_ignored: None,
        review: None,
        disputes: crate::domain::dispute::Disputes::default(),
        notes_round: crate::domain::review::NotesRound::default(),
        pr_template: None,
        start_taken_back_at: None,
        held_for_yes: false,
        kept_from_batch: false,
        request_text: None,
        labels: Vec::new(),
        assigned_to_others: Vec::new(),
        unfinished: None,
        changed_paths: None,
        qa_decision: None,
        left_blocked: false,
        route: None,
        plan: None,
        step: None,
        step_at: None,
        url: None,
        tldr: None,
        links: None,
        parent: None,
        worker: None,
        pr: None,
        requested_review: None,
        next: None,
        history: History::default(),
    }
}

/// A new loose request Item `<owner>-<name>-req-<k>` of `repo` titled `title`, the next `<k>`,
/// with its first line [`REQUESTED`]: the Feature Item a Brainstorm design starts (P4 Task 8,
/// `brainstorm::as_feature` sets it up). Its id and the Item.
pub(crate) fn new_request_item(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
    title: String,
    now: &Timestamp,
) -> (ItemId, Item) {
    let number = next_request_number(state, inbox, repo);
    let mut item = new_item(number.into(), repo, title, Some(REQUEST_TYPE.to_owned()));
    item.add_line(now, REQUESTED.to_owned());
    (ItemId::of_request(repo, number.k()), item)
}

/// The request `id` (`doc`) becomes the request Item `<owner>-<name>-req-<k>` of `repo`,
/// titled `title` (the request's words, or the issue draft's title) with the rest of its text
/// `rest` (the draft's What and Done when: `Item::request_text`), what the rater and the Worker
/// read fenced as data, with `lines` after its first ([`accepted`]).
pub(crate) fn request_item(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    repo: &RepoName,
    (title, rest): (String, Option<String>),
    lines: &[String],
    ctx: &WorkContext<'_>,
) -> Patch {
    let number = next_request_number(state, inbox, repo);
    let mut item = new_item(number.into(), repo, title, Some(REQUEST_TYPE.to_owned()));
    item.request_text = rest;
    let item_id = ItemId::of_request(repo, number.k());
    accepted(state, inbox, (id, doc), repo, (item_id, item), lines, ctx)
}

/// The request `id` (`doc`) becomes the Item of the issue `repo#number` Jarvis created from its
/// draft, titled `title`, with `lines` after its first ([`accepted`]): it is rated on its
/// issue, as a picked issue is.
pub(crate) fn issue_item(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    (repo, number): (&RepoName, u32),
    title: String,
    lines: &[String],
    ctx: &WorkContext<'_>,
) -> Patch {
    let mut item = new_item(ItemNumber::Int(number), repo, title, None);
    item.url = Some(format!("https://github.com/{repo}/issues/{number}"));
    let item_id = ItemId::of_issue(repo, number);
    accepted(state, inbox, (id, doc), repo, (item_id, item), lines, ctx)
}

/// The request `id` becomes `item`, the Run's last: its first history line [`REQUESTED`], then
/// `lines`,
/// `repo` among the Run's repositories when the Run has it in no case, the doc's `item` (its `question` kept), and the Item's rating (`to_rate`: none for an Item
/// that is no `todo`, `resume` or `in-review`, or a parked one).
fn accepted(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    repo: &RepoName,
    (item_id, mut item): (ItemId, Item),
    lines: &[String],
    ctx: &WorkContext<'_>,
) -> Patch {
    let now = ctx.wake.now;
    let mut next = state.clone();
    item.add_line(now, REQUESTED.to_owned());
    for line in lines {
        item.add_line(now, line.clone());
    }
    // "Hold for my Yes" (D5): its loose start card asks it once rated.
    item.held_for_yes = matches!(doc, InboxDoc::Request { hold: true, .. });
    // The flow the user picked in Describe (P4 Task 6); none: the proposal at its rating. A pick
    // the repository does not have is named on the doc (review m7), never dropped in silence.
    let mut unknown = None;
    if let InboxDoc::Request {
        flow: Some(flow), ..
    } = doc
    {
        if !super::flow::has_flow(state, inbox, repo.as_str(), flow) {
            unknown = Some(super::flow::no_flow(repo.as_str(), flow));
        } else if let Some(refusal) = super::flow::flow_refusal_for(&item, flow) {
            unknown = Some(refusal.to_owned());
        } else {
            super::flow::pick(&mut item, flow);
        }
    }
    next.items.insert(item_id.clone(), item);
    if let Some(run) = next.workspace.live_mut() {
        let known = run
            .repos
            .iter()
            .any(|known| known.eq_ignore_ascii_case(repo.as_str()));
        if !known {
            run.repos.insert(repo.as_str().to_owned());
        }
    }
    let work = to_rate(&next, &parked(&next, inbox))
        .into_iter()
        .filter(|work| matches!(work, Work::Rate { item, .. } if *item == item_id))
        .collect();
    let mut doc = doc.clone();
    doc.take(now, unknown);
    let question = doc.question().cloned();
    doc.set_request_outcome(Some(item_id), question);
    Patch {
        state: Some(next),
        inbox: BTreeMap::from([(id.clone(), doc)]),
        asked: Vec::new(),
        work,
        ..Patch::default()
    }
}

/// The request `id` asks [`WHICH_REPOSITORY`] (see [`take_request`]); with no clone on any
/// machine to offer, it is rejected with [`NO_REPOSITORY_YET`].
fn ask(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    ctx: &WorkContext<'_>,
) -> Patch {
    let now = ctx.wake.now;
    let mut next = state.clone();
    let Some(source) = next.workspace.live().map(|batch| batch.source.clone()) else {
        return Patch::default();
    };
    let options: Vec<String> = candidates(&source, state, ctx.clones)
        .iter()
        .map(ToString::to_string)
        .collect();
    if options.is_empty() {
        return rejected(id, doc, now, NO_REPOSITORY_YET);
    }
    let prefix = gate_prefix(state);
    let asked = next_question_id(&prefix, &mut next.workspace, &state.questions, inbox);
    next.questions.insert(
        asked.clone(),
        Question::Choice {
            item: None,
            repo: Some(String::new()),
            question: WHICH_REPOSITORY.to_owned(),
            recommended: None,
            why: None,
            evidence: id.as_str().to_owned(),
            options,
            notes: None,
            draft: None,
            merge: None,
            clean_up: None,
            setup: None,
            round: None,
            dispute: None,
            link: None,
            lane: None,
            asked_at: now.clone(),
        },
    );
    let mut doc = doc.clone();
    doc.take(now, None);
    doc.set_request_outcome(None, Some(asked.clone()));
    Patch {
        state: Some(next),
        inbox: BTreeMap::from([(id.clone(), doc)]),
        asked: vec![asked],
        ..Patch::default()
    }
}

/// The request `id`, asked [`WHICH_REPOSITORY`], carries on with `answer`: the repository it
/// names ([`accept`]); an answer that names a repository no host holds a clone of rejects the
/// request with [`no_clone_note`], and one that names no repository with [`NOT_A_REPOSITORY`]
/// (spec §3, "Answers to the start step's own Questions").
#[must_use]
pub(crate) fn continue_request(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    answer: &str,
    ctx: &WorkContext<'_>,
) -> Patch {
    let answer = answer.trim();
    match RepoName::new(answer) {
        Ok(repo) => accept(state, inbox, id, doc, &repo, ctx),
        Err(_) => rejected(id, doc, ctx.wake.now, NOT_A_REPOSITORY),
    }
}

/// The request doc that asked the Question `question`, when one did: a "Which repository?"
/// choice is known by the request that names it, not by its id.
#[must_use]
pub(crate) fn asked_by<'a>(
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    question: &QuestionId,
) -> Option<(&'a InboxId, &'a InboxDoc)> {
    inbox.iter().find(|(_, doc)| {
        matches!(doc, InboxDoc::Request { item: None, question: Some(asked), .. } if asked == question)
    })
}

/// What the read of the issue the request `request` names commits (`WorkOutcome::RequestRead`):
/// a failed read rejects it with its reason; an issue that is an Item by now (a second
/// request for it) with [`already_note`]; a closed one with [`closed_note`]; else its row
/// becomes the Item (`source: "hud"`, [`accepted`]). `None` when the doc is gone (withdrawn)
/// or done otherwise since.
#[must_use]
pub(crate) fn request_read(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (request, key): (&InboxId, &IssueKey),
    outcome: &Result<Row, String>,
    hold: Option<bool>,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    // An Add work link's read lands whether its doc is there or was dismissed (fix round 1, I2).
    if let Some(hold) = hold {
        let doc = inbox
            .get(request)
            .filter(|doc| matches!(doc, InboxDoc::AddWork { .. }));
        return add_work_read(state, inbox, (request, doc, key), hold, outcome, now);
    }
    let doc = inbox.get(request)?;
    if let InboxDoc::AddWork { hold, .. } = doc {
        // A read sent before the link carried its hold (a stored one): its doc's.
        return add_work_read(state, inbox, (request, Some(doc), key), *hold, outcome, now);
    }
    let InboxDoc::Request {
        item: None,
        question,
        done_at,
        ..
    } = doc
    else {
        return None;
    };
    if done_at.is_some() && question.is_none() {
        return None;
    }
    let row = match outcome {
        Ok(row) => row,
        Err(reason) => return Some(rejected(request, doc, now, reason)),
    };
    let Some(key) = &row.key else {
        return Some(rejected(request, doc, now, NOT_AN_ISSUE));
    };
    if let Some(known) = known_item(state, &row.id) {
        return Some(rejected(request, doc, now, &already_note(known)));
    }
    // A request's row has no board Status: `done` is its issue's state.
    if row.class == Class::Done {
        return Some(rejected(request, doc, now, &closed_note(key)));
    }
    let mut item = item_of(row);
    FROM_THE_HUD.clone_into(&mut item.source);
    Some(accepted(
        state,
        inbox,
        (request, doc),
        &key.repo,
        (row.id.clone(), item),
        &[],
        ctx,
    ))
}

/// What the read of an issue a `request` or an `addWork` doc names commits when the issue is an
/// Item already in `state`, the whole workspace (any batch, or loose): the request rejected with
/// [`already_note`], the `addWork` doc as it is (`Some` of an empty patch). `None` when the read
/// failed or names no Item `state` holds: the loose group's rules decide it
/// ([`request_read`]).
#[must_use]
pub(crate) fn read_of_a_known_item(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    request: &InboxId,
    outcome: &Result<Row, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let row = outcome.as_ref().ok()?;
    let known = known_item(state, &row.id)?;
    match inbox.get(request)? {
        doc @ InboxDoc::Request {
            item: None,
            done_at,
            question,
            ..
        } if done_at.is_none() || question.is_some() => {
            Some(rejected(request, doc, now, &already_note(known)))
        }
        _ => Some(Patch::default()),
    }
}

/// The note of an Add work link whose issue read failed (board 4.1's FAILS): "No access: <the
/// code host's reason>".
fn no_access_note(reason: &str) -> String {
    format!("No access: {reason}")
}

/// A loose Item's first history line when it came from Add work's links (board 4.1).
const ADDED: &str = "Added from the HUD";

/// The note of an `addWork` ref that names no issue. It does not quote the text.
const NOT_AN_ISSUE_LINK: &str = "not an issue: write owner/repo#n or an issue link";

/// What taking the `addWork` doc `id` does (board 4.1), at `taken_at`: each ref that names an
/// issue of a repository (`owner/repo#n` or an issue link) and is no Item yet is read
/// (`Work::ReadRequest` with the doc's id, which the loose group's task runs), and becomes a loose
/// Item once read ([`add_work_read`]). The doc is taken at once, its `items` the Items it
/// makes, its note one line per ref it does not make an Item of. A ref of a repository that is
/// not connected connects it once its Item is in (the setup card, P1 rule 2).
#[must_use]
pub(crate) fn take_add_work(
    state: &HudState,
    id: &InboxId,
    doc: &InboxDoc,
    taken_at: &Timestamp,
) -> Patch {
    let InboxDoc::AddWork { refs, hold, .. } = doc else {
        return Patch::default();
    };
    let mut made: Vec<ItemId> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut work = Vec::new();
    for (k, text) in refs.iter().enumerate() {
        let ordinal = k.saturating_add(1);
        let Some((repo, n)) = issue_ref(text).and_then(|found| Some((found.repo?, found.n))) else {
            notes.push(format!("link {ordinal}: {NOT_AN_ISSUE_LINK}"));
            continue;
        };
        let item = ItemId::of_issue(&repo, n);
        if let Some(known) = known_item(state, &item) {
            notes.push(format!("link {ordinal}: {}", already_note(known)));
            continue;
        }
        if made.contains(&item) {
            continue;
        }
        made.push(item);
        work.push(Work::ReadRequest {
            request: id.clone(),
            key: IssueKey { repo, number: n },
            hold: Some(*hold),
        });
    }
    let mut doc = doc.clone();
    doc.take(taken_at, (!notes.is_empty()).then(|| notes.join("; ")));
    if let InboxDoc::AddWork { items, .. } = &mut doc {
        *items = made;
    }
    Patch {
        inbox: BTreeMap::from([(id.clone(), doc)]),
        work,
        ..Patch::default()
    }
}

/// The reads a restart lost (Ruling R13): for each taken `addWork` doc, a
/// [`Work::ReadRequest`] of each Item it lists that the state does not hold, whose read did not
/// note it closed. Sent again on resume, so no link is lost. A read that failed or found the
/// issue closed took its link out of `items` (fix round 2, I3b): it is not read again.
#[must_use]
pub(crate) fn lost_add_work_reads(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Vec<Work> {
    let mut work = Vec::new();
    for (id, doc) in inbox {
        let InboxDoc::AddWork {
            refs,
            items,
            note,
            hold,
            done_at: Some(_),
            ..
        } = doc
        else {
            continue;
        };
        let mut sent: Vec<ItemId> = Vec::new();
        for text in refs {
            let Some((repo, n)) = issue_ref(text).and_then(|found| Some((found.repo?, found.n)))
            else {
                continue;
            };
            let item = ItemId::of_issue(&repo, n);
            let key = IssueKey { repo, number: n };
            let closed = note
                .as_deref()
                .is_some_and(|note| note.contains(&closed_note(&key)));
            if items.contains(&item)
                && !sent.contains(&item)
                && known_item(state, &item).is_none()
                && !closed
            {
                sent.push(item);
                work.push(Work::ReadRequest {
                    request: id.clone(),
                    key,
                    hold: Some(*hold),
                });
            }
        }
    }
    work
}

/// What the read of one issue an `addWork` doc names commits (`WorkOutcome::RequestRead` with
/// the doc's id), in the loose group: its row becomes a loose Item (`source: "hud"`, no batch,
/// the line [`ADDED`]) and is rated, held for the user's Yes with `hold`, whether its doc
/// (`None`: dismissed) is still there; an issue that is an Item by now changes nothing; a
/// closed one adds its reason to the doc's note, a read that failed [`no_access_note`], and
/// either takes the link out of the doc's `items` (it made no Item).
fn add_work_read(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc, key): (&InboxId, Option<&InboxDoc>, &IssueKey),
    hold: bool,
    outcome: &Result<Row, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let noted = |reason: String| {
        // A dismissed doc has no note to write.
        let mut doc = doc?.clone();
        if let InboxDoc::AddWork { note, items, .. } = &mut doc {
            // The link made no Item: it leaves the doc's `items` (fix round 2, I3b), so a doc
            // whose every link failed made none.
            let link = ItemId::of_issue(&key.repo, key.number);
            let had = items.len();
            items.retain(|item| !item.as_str().eq_ignore_ascii_case(link.as_str()));
            // A read a restart sends again does not write its reason twice (R13).
            let said = note
                .as_deref()
                .is_some_and(|before| before.split("; ").any(|said| said == reason));
            if said && items.len() == had {
                return None;
            }
            if !said {
                *note = Some(match note.take() {
                    Some(before) => format!("{before}; {reason}"),
                    None => reason,
                });
            }
        }
        Some(Patch {
            inbox: BTreeMap::from([(id.clone(), doc)]),
            ..Patch::default()
        })
    };
    let row = match outcome {
        Ok(row) => row,
        // Board 4.1's FAILS: the code host's reason.
        Err(reason) => return noted(no_access_note(reason)),
    };
    if row.key.is_none() || known_item(state, &row.id).is_some() {
        return None;
    }
    if row.class == Class::Done {
        return noted(closed_note(key));
    }
    let mut item = item_of(row);
    FROM_THE_HUD.clone_into(&mut item.source);
    item.batch = None;
    // "Hold for my Yes" (D5): its loose start card asks it once rated.
    item.held_for_yes = hold;
    // The flow the user picked for its link (P4 Task 6); none: the proposal at its rating. A pick
    // the repository does not have is named on the doc's note (review m7).
    let mut unknown = None;
    if let Some((ordinal, flow)) = doc.and_then(|doc| picked_for(doc, key)) {
        let refusal = if super::flow::has_flow(state, inbox, key.repo.as_str(), &flow) {
            super::flow::flow_refusal_for(&item, &flow).map(str::to_owned)
        } else {
            Some(super::flow::no_flow(key.repo.as_str(), &flow))
        };
        match refusal {
            None => super::flow::pick(&mut item, &flow),
            Some(why) => {
                let reason = format!("link {ordinal}: {why}");
                unknown = doc.map(|doc| (doc.clone(), reason));
            }
        }
    }
    item.add_line(now, ADDED.to_owned());
    let mut next = state.clone();
    next.items.insert(row.id.clone(), item);
    let work = to_rate(&next, &parked(&next, inbox))
        .into_iter()
        .filter(|work| matches!(work, Work::Rate { item, .. } if *item == row.id))
        .collect();
    // The note of an unknown pick, once (a read a restart sends again does not write it twice).
    let inbox_docs = unknown
        .and_then(|(mut doc, reason)| {
            let InboxDoc::AddWork { note, .. } = &mut doc else {
                return None;
            };
            let said = note
                .as_deref()
                .is_some_and(|before| before.split("; ").any(|said| said == reason));
            if said {
                return None;
            }
            *note = Some(match note.take() {
                Some(before) => format!("{before}; {reason}"),
                None => reason,
            });
            Some(BTreeMap::from([(id.clone(), doc)]))
        })
        .unwrap_or_default();
    Some(Patch {
        state: Some(next),
        inbox: inbox_docs,
        work,
        ..Patch::default()
    })
}

/// The flow an `addWork` doc picked for the link of `key` (`flows`, by the ref as written, read
/// as `issue_ref` reads it, any case), with the link's place among the doc's `refs` (from 1);
/// none when the user picked none.
fn picked_for(doc: &InboxDoc, key: &IssueKey) -> Option<(usize, FlowId)> {
    let InboxDoc::AddWork { refs, flows, .. } = doc else {
        return None;
    };
    flows.iter().find_map(|(text, flow)| {
        let found = issue_ref(text)?;
        let same =
            found.n == key.number && found.repo?.as_str().eq_ignore_ascii_case(key.repo.as_str());
        let ordinal = refs
            .iter()
            .position(|written| written == text)
            .map_or(1, |at| at.saturating_add(1));
        same.then(|| (ordinal, flow.clone()))
    })
}

/// The request `id` rejected at `now` with `note`: no `item`, no `question` (the HUD then
/// lets the user dismiss it).
fn rejected(id: &InboxId, doc: &InboxDoc, now: &Timestamp, note: &str) -> Patch {
    let mut doc = doc.clone();
    doc.take(now, Some(note.to_owned()));
    doc.set_request_outcome(None, None);
    Patch {
        inbox: BTreeMap::from([(id.clone(), doc)]),
        ..Patch::default()
    }
}

/// The live Item whose id is `item`, ASCII case ignored (`Acme/Demo#7` is `acme-demo-7`).
fn known_item<'a>(state: &'a HudState, item: &ItemId) -> Option<&'a ItemId> {
    state
        .items
        .keys()
        .find(|known| known.as_str().eq_ignore_ascii_case(item.as_str()))
}

/// The next `req-<k>` of `repo`: one above the highest of that repository among the live
/// Items and the Items the inbox's requests name (an Item a later Run dropped), so no
/// request doc ever names another Item than its own.
fn next_request_number(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
) -> RequestNumber {
    let live = state.items.iter().filter_map(|(id, item)| {
        RequestNumber::of(&item.n)
            .filter(|_| repo.as_str().eq_ignore_ascii_case(&item.repo))
            .map(RequestNumber::k)
            .or_else(|| id.request_of(repo))
    });
    let named = inbox
        .values()
        .filter_map(InboxDoc::item)
        .filter_map(|id| id.request_of(repo));
    let highest = live.chain(named).max().unwrap_or(0);
    RequestNumber(highest.saturating_add(1))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::{
        CloneCandidate, IssueRef, REQUESTED, RepoMatch, WHICH_REPOSITORY, candidates, issue_ref,
        match_repo, request_read, take_request,
    };
    use crate::domain::answers::take_answer;
    use crate::domain::carry::examples::{item, request, state};
    use crate::domain::examples::{at, item_id};
    use crate::domain::issue_draft::WOULD_DRAFT;
    use crate::domain::rules::{
        BoardCommit, Patch, RatingSubject, Taking, Work, in_context, in_context_guarded,
    };
    use crate::domain::workspace::BatchState;
    use crate::domain::{
        BoardFields, Class, HudState, InboxDoc, InboxId, IssueKey, ItemId, ItemNumber, Question,
        QuestionId, RepoName, Row, Source, Timestamp,
    };

    const NOW: &str = "2026-11-01T12:00:00.000Z";
    const REQUEST: &str = "1793534400000-request-r1";

    fn now() -> Timestamp {
        at(NOW)
    }

    fn inbox_id(text: &str) -> InboxId {
        InboxId::new(text).unwrap()
    }

    /// A `request` doc of `kind` with `text`, and `repo` when the text named one.
    fn request_doc(kind: &str, repo: Option<&str>, text: &str) -> InboxDoc {
        serde_json::from_value(json!({
            "kind": "request", "type": kind, "repo": repo, "text": text, "attachments": [],
            "at": "2026-11-01T11:59:00.000Z", "doneAt": null, "note": null
        }))
        .unwrap()
    }

    /// A Run waiting at the gate over project acme/6, with acme/demo among its repositories,
    /// and Items acme-demo-17 and acme-demo-req-1.
    fn waiting() -> HudState {
        let mut state = state(
            vec![
                ("acme-demo-17", item("acme/demo", 17, "todo")),
                ("acme-demo-req-1", request("acme/demo", 1, "Add a column")),
            ],
            vec![],
        );
        crate::domain::examples::put_batch(&mut state);
        state
    }

    /// The local clones of `common`'s site: acme/demo and acme/api.
    fn site_clones() -> Vec<CloneCandidate> {
        vec![clone("acme/demo", "demo"), clone("acme/api", "api")]
    }

    fn take_at(state: &HudState, doc: &InboxDoc, board: BoardCommit) -> Option<Taking> {
        let inbox = BTreeMap::from([(inbox_id(REQUEST), doc.clone())]);
        in_context(&now(), &site_clones(), |ctx| {
            take_request(state, &inbox, &inbox_id(REQUEST), doc, ctx, board)
        })
    }

    fn taken(taking: Option<Taking>) -> Patch {
        let Some(Taking::Taken(patch)) = taking else {
            panic!("{taking:?}");
        };
        patch
    }

    fn take(state: &HudState, doc: &InboxDoc) -> Patch {
        taken(take_at(state, doc, BoardCommit::Landed))
    }

    /// [`take`] under the write guard: a `text` request becomes its request Item at once, as
    /// before the issue draft (D12), with the line "would draft the issue".
    fn take_guarded(state: &HudState, doc: &InboxDoc) -> Patch {
        let inbox = BTreeMap::from([(inbox_id(REQUEST), doc.clone())]);
        taken(in_context_guarded(&now(), &site_clones(), true, |ctx| {
            take_request(
                state,
                &inbox,
                &inbox_id(REQUEST),
                doc,
                ctx,
                BoardCommit::Landed,
            )
        }))
    }

    /// The request doc of `patch`: its `doneAt`, `note`, `item` and `question`.
    fn outcome(patch: &Patch) -> (Option<&str>, Option<&str>, Option<&str>, Option<&str>) {
        let InboxDoc::Request {
            done_at,
            note,
            item,
            question,
            ..
        } = &patch.inbox[&inbox_id(REQUEST)]
        else {
            panic!("{patch:?}");
        };
        (
            done_at.as_ref().map(Timestamp::as_str),
            note.as_deref(),
            item.as_ref().map(ItemId::as_str),
            question.as_ref().map(QuestionId::as_str),
        )
    }

    fn rejected_with(patch: &Patch) -> &str {
        let (done_at, note, item, question) = outcome(patch);
        assert_eq!(
            (done_at, item, question),
            (Some(NOW), None, None),
            "{patch:?}"
        );
        assert!(patch.state.is_none() && patch.work.is_empty(), "{patch:?}");
        note.unwrap()
    }

    #[test]
    fn under_the_guard_a_text_request_with_one_match_becomes_a_todo_req_item_rated_on_its_text() {
        let patch = take_guarded(&waiting(), &request_doc("text", None, "the api times out"));
        assert_eq!(
            outcome(&patch),
            (Some(NOW), None, Some("acme-api-req-1"), None)
        );
        let state = patch.state.unwrap();
        let made = &state.items[&item_id("acme-api-req-1")];
        assert_eq!(made.n, ItemNumber::Text("req-1".to_owned()));
        assert_eq!(
            (
                made.repo.as_str(),
                made.title.as_str(),
                made.item_type.as_deref()
            ),
            ("acme/api", "the api times out", Some("Request"))
        );
        assert_eq!((made.source.as_str(), made.class), ("hud", Class::Todo));
        let lines: Vec<&String> = made.history.values().collect();
        assert_eq!(lines, [REQUESTED, WOULD_DRAFT]);
        assert_eq!(state.items.keys().last(), Some(&item_id("acme-api-req-1")));
        let repos = &state.workspace.last().unwrap().repos;
        assert!(repos.contains("acme/api"), "{repos:?}");
        let Work::Rate { item, subject } = &patch.work[0] else {
            panic!("{:?}", patch.work);
        };
        assert_eq!(item.as_str(), "acme-api-req-1");
        let RatingSubject::Request { repo, number, text } = subject else {
            panic!("{subject:?}");
        };
        assert_eq!(
            (repo.as_str(), number.k(), text.as_str()),
            ("acme/api", 1, "the api times out")
        );
        assert_eq!(patch.work.len(), 1);
    }

    /// D5: a request with "Hold for my Yes" makes an Item held for the user's Yes (its loose
    /// start card asks it once rated); one without makes an Item that starts once rated.
    #[test]
    fn a_request_with_hold_makes_a_held_item() {
        for hold in [true, false] {
            let mut doc = request_doc("text", None, "the api times out");
            if let InboxDoc::Request { hold: held, .. } = &mut doc {
                *held = hold;
            }
            let patch = take_guarded(&waiting(), &doc);
            let state = patch.state.unwrap();
            assert_eq!(
                state.items[&item_id("acme-api-req-1")].held_for_yes,
                hold,
                "hold {hold}"
            );
        }
    }

    #[test]
    fn a_text_request_numbers_its_item_one_above_the_highest_req_of_its_repository() {
        let mut state = waiting();
        state
            .items
            .insert(item_id("acme-demo-req-4"), request("acme/demo", 4, "Old"));
        let patch = take_guarded(
            &state,
            &request_doc("text", Some("acme/demo"), "Add a filter"),
        );
        assert_eq!(outcome(&patch).2, Some("acme-demo-req-5"));
        let repos = &patch
            .state
            .unwrap()
            .workspace
            .last()
            .cloned()
            .unwrap()
            .repos;
        assert_eq!(repos.len(), 1, "acme/demo was the batch's: {repos:?}");
    }

    #[test]
    fn a_text_request_with_no_or_several_matches_asks_which_repository() {
        for text in ["Fix the login", "the demo calls the api"] {
            let patch = take(&waiting(), &request_doc("text", None, text));
            assert_eq!(
                outcome(&patch),
                (Some(NOW), None, None, Some("run-1")),
                "{text}"
            );
            assert_eq!(patch.asked, [QuestionId::new("run-1").unwrap()]);
            assert_eq!(patch.work, Vec::new());
            let state = patch.state.unwrap();
            let Question::Choice {
                item,
                repo,
                question,
                evidence,
                options,
                asked_at,
                ..
            } = &state.questions[&QuestionId::new("run-1").unwrap()]
            else {
                panic!("{:?}", state.questions);
            };
            assert_eq!((item, repo.as_deref()), (&None, Some("")));
            assert_eq!(
                (question.as_str(), evidence.as_str(), asked_at.as_str()),
                (WHICH_REPOSITORY, REQUEST, NOW)
            );
            assert_eq!(options, &["acme/demo", "acme/api"]);
            assert_eq!(state.items.len(), 2, "no Item yet");
        }
    }

    /// The answer carries on with the repository it names, in the answer's commit; one that
    /// names no clone rejects the request with the hosts' hint (spec §3).
    #[test]
    fn an_answer_to_which_repository_carries_on_with_that_repository() {
        let doc = request_doc("text", None, "Fix the login");
        let asked = take(&waiting(), &doc);
        let state = asked.state.clone().unwrap();
        let asked_at = state.questions[&QuestionId::new("run-1").unwrap()]
            .asked_at()
            .clone();
        // acme/api: the words go to the issue draft (D12), its question the draft's id.
        let draft = format!("{REQUEST}-draft");
        for (answer, drafts, note) in [
            ("acme/api", true, None),
            (
                "acme/web",
                false,
                Some(
                    "no machine holds a clone of acme/web yet: add one of its issues by its link, and Jarvis clones it",
                ),
            ),
            (
                "Fix it in the api",
                false,
                Some("not a repository: answer with one of the options, owner/name"),
            ),
        ] {
            let answer_id = inbox_id("1793534400100-answer-a1");
            let answer_doc: InboxDoc = serde_json::from_value(json!({
                "kind": "answer", "question": "run-1", "questionAskedAt": asked_at,
                "answer": answer, "attachments": [], "at": NOW, "doneAt": null, "note": null
            }))
            .unwrap();
            let mut inbox = asked.inbox.clone();
            inbox.insert(answer_id.clone(), answer_doc.clone());
            let patch = taken(in_context(&now(), &site_clones(), |ctx| {
                take_answer(
                    &state,
                    &inbox,
                    &answer_id,
                    &answer_doc,
                    ctx,
                    BoardCommit::Landed,
                )
            }));
            assert_eq!(patch.inbox[&answer_id].done_at(), Some(&now()), "{answer}");
            let (done_at, noted, made, question) = outcome(&patch);
            assert_eq!((done_at, noted, made), (Some(NOW), note, None), "{answer}");
            let kept = drafts.then_some(draft.as_str());
            assert_eq!(
                question, kept,
                "{answer}: a rejected request names no question"
            );
            let drafted = patch.work.iter().any(
                |work| matches!(work, Work::DraftIssue { repo, .. } if repo.as_str() == "acme/api"),
            );
            assert_eq!(drafted, drafts, "{answer}");
        }
    }

    /// A "Which repository?" choice and its answer doc, taken or not, `answer`.
    fn answered(
        asked: &Patch,
        answer: &str,
        taken: bool,
        clarify: bool,
    ) -> (HudState, BTreeMap<InboxId, InboxDoc>, InboxId, InboxDoc) {
        let state = asked.state.clone().unwrap();
        let asked_at = state.questions[&QuestionId::new("run-1").unwrap()]
            .asked_at()
            .clone();
        let answer_id = inbox_id("1793534400100-answer-a1");
        let answer_doc: InboxDoc = serde_json::from_value(json!({
            "kind": "answer", "question": "run-1", "questionAskedAt": asked_at,
            "answer": answer, "clarify": clarify, "attachments": [], "at": NOW,
            "doneAt": taken.then_some(NOW), "note": null
        }))
        .unwrap();
        let mut inbox = asked.inbox.clone();
        inbox.insert(answer_id.clone(), answer_doc.clone());
        (state, inbox, answer_id, answer_doc)
    }

    /// Ruling B-T12c: a boarded Run that resumes stays `waiting` until its Board commit, and
    /// the hosts' clones are not known yet: the answer waits for that commit whatever the
    /// Run's state; with no live Run it is taken with "no batch is open".
    #[test]
    fn a_which_repository_answer_waits_for_the_board_commit_whatever_the_run_state() {
        let asked = take(&waiting(), &request_doc("text", None, "Fix the login"));
        let (state, inbox, answer_id, answer_doc) = answered(&asked, "acme/api", false, false);
        let at = |state: &HudState, board| {
            in_context(&now(), &[], |ctx| {
                take_answer(state, &inbox, &answer_id, &answer_doc, ctx, board)
            })
        };
        assert_eq!(
            at(&state, BoardCommit::Awaited),
            None,
            "waiting, not boarded"
        );
        let mut stopped = state.clone();
        if let Some(run) = stopped.workspace.last_mut() {
            run.state = BatchState::Closed;
        }
        let patch = taken(at(&stopped, BoardCommit::Awaited));
        let InboxDoc::Answer { note, .. } = &patch.inbox[&answer_id] else {
            panic!("{patch:?}");
        };
        assert_eq!(note.as_deref(), Some("no batch is open"));
        assert!(patch.state.is_none());
    }

    /// The restart branch: a request asked, whose answer was taken before an engine restart
    /// lost its issue read, carries on when the actor takes it again; an untaken or clarify
    /// answer does not.
    #[test]
    fn a_request_answered_before_a_restart_carries_on_when_taken_again() {
        let mut state = waiting();
        state
            .items
            .insert(item_id("acme-api-5"), item("acme/api", 5, "todo"));
        let doc = request_doc("issue", None, "#101");
        let asked = take(&state, &doc);
        assert_eq!(outcome(&asked).3, Some("run-1"));
        let asked_doc = asked.inbox[&inbox_id(REQUEST)].clone();
        let again = |taken: bool, clarify: bool| {
            let (state, inbox, _, _) = answered(&asked, "acme/demo", taken, clarify);
            in_context(&now(), &site_clones(), |ctx| {
                take_request(
                    &state,
                    &inbox,
                    &inbox_id(REQUEST),
                    &asked_doc,
                    ctx,
                    BoardCommit::Landed,
                )
            })
        };
        let key = IssueKey {
            repo: RepoName::new("acme/demo").unwrap(),
            number: 101,
        };
        assert_eq!(
            taken(again(true, false)).work,
            [Work::ReadRequest {
                request: inbox_id(REQUEST),
                key,
                hold: None,
            }]
        );
        assert_eq!(again(false, false), None, "the answer is not taken yet");
        assert_eq!(again(true, true), None, "a clarify names no repository");
    }

    /// Ruling B-T12a: a request asked whose Question is gone (a new Run's board dropped it)
    /// is taken again as an untaken one: asked under a new id, the old answer superseded.
    #[test]
    fn a_done_request_whose_question_is_gone_is_asked_again_under_a_new_id() {
        let asked = take(&waiting(), &request_doc("text", None, "Fix the login"));
        let (_, inbox, _, _) = answered(&asked, "acme/api", true, false);
        let asked_doc = asked.inbox[&inbox_id(REQUEST)].clone();
        // A new Run's board: the old Run's Question with no Item is gone.
        let fresh = waiting();
        let patch = taken(in_context(&now(), &site_clones(), |ctx| {
            take_request(
                &fresh,
                &inbox,
                &inbox_id(REQUEST),
                &asked_doc,
                ctx,
                BoardCommit::Landed,
            )
        }));
        assert_eq!(outcome(&patch), (Some(NOW), None, None, Some("run-2")));
        assert_eq!(patch.asked, [QuestionId::new("run-2").unwrap()]);
        let state = patch.state.unwrap();
        assert_eq!(
            state.questions[&QuestionId::new("run-2").unwrap()].text(),
            WHICH_REPOSITORY
        );
    }

    /// Ruling B-T12d: an accepted request adds its repository to the Run's, which
    /// does not make it one of the scope's: a bare `#n` still takes the scope's only
    /// repository, and the new one does not rank first among the candidates.
    #[test]
    fn a_request_for_a_new_repository_does_not_join_the_scope() {
        let clones = vec![clone("acme/api", "api"), clone("acme/demo", "demo")];
        let mut state = waiting();
        for (k, text) in [(1, "the api times out"), (2, "the api is slow")] {
            let inbox = BTreeMap::new();
            let doc = request_doc("text", Some("acme/api"), text);
            let patch = taken(in_context_guarded(&now(), &clones, true, |ctx| {
                take_request(
                    &state,
                    &inbox,
                    &inbox_id(REQUEST),
                    &doc,
                    ctx,
                    BoardCommit::Landed,
                )
            }));
            state = patch.state.unwrap();
            assert!(
                state
                    .items
                    .contains_key(&item_id(&format!("acme-api-req-{k}")))
            );
        }
        let repos = &state.workspace.last().unwrap().repos;
        assert!(repos.contains("acme/api"), "{repos:?}");

        let doc = request_doc("issue", None, "#101");
        let inbox = BTreeMap::new();
        let patch = taken(in_context(&now(), &clones, |ctx| {
            take_request(
                &state,
                &inbox,
                &inbox_id(REQUEST),
                &doc,
                ctx,
                BoardCommit::Landed,
            )
        }));
        assert_eq!(
            patch.work,
            [Work::ReadRequest {
                request: inbox_id(REQUEST),
                key: IssueKey {
                    repo: RepoName::new("acme/demo").unwrap(),
                    number: 101
                },
                hold: None,
            }]
        );
        let scope = state.workspace.last().unwrap().source.clone();
        let ranked: Vec<String> = candidates(&scope, &state, &clones)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(ranked, ["acme/demo", "acme/api"]);
    }

    #[test]
    fn an_issue_request_reads_its_issue_first_and_leaves_the_doc_untaken() {
        for (repo, text) in [
            (None, "acme/demo#101"),
            (Some("acme/demo"), "https://github.com/acme/demo/issues/101"),
            (None, "#101"),
        ] {
            let patch = take(&waiting(), &request_doc("issue", repo, text));
            let key = IssueKey {
                repo: RepoName::new("acme/demo").unwrap(),
                number: 101,
            };
            assert_eq!(
                patch,
                Patch {
                    work: vec![Work::ReadRequest {
                        request: inbox_id(REQUEST),
                        key,
                        hold: None,
                    }],
                    ..Patch::default()
                },
                "{text}: the batch's only repository for a bare #n"
            );
        }
    }

    #[test]
    fn a_bare_issue_number_in_a_run_of_several_repositories_asks() {
        let mut state = waiting();
        state
            .items
            .insert(item_id("acme-api-5"), item("acme/api", 5, "todo"));
        let patch = take(&state, &request_doc("issue", None, "#101"));
        assert_eq!(outcome(&patch).3, Some("run-1"));
    }

    #[test]
    fn a_request_is_rejected_with_its_note() {
        let cases = [
            // P5-R38: a text request's draft call needs a clone; the note says how to get one,
            // never "a clone folder in Settings, Hosts".
            (
                request_doc("text", Some("acme/web"), "Add dark mode"),
                "no machine holds a clone of acme/web yet: add one of its issues by its link, and Jarvis clones it",
            ),
            (
                request_doc("issue", None, "acme/demo#17"),
                "already an Item: acme-demo-17",
            ),
            (
                request_doc("issue", None, "Acme/Demo#17"),
                "already an Item: acme-demo-17",
            ),
            (
                request_doc("issue", None, "the login is broken"),
                "not an issue: write #n, owner/repo#n or an issue URL",
            ),
        ];
        for (doc, note) in cases {
            assert_eq!(rejected_with(&take(&waiting(), &doc)), note, "{doc:?}");
        }
    }

    /// P5-R38: an `issue` request of a repository no machine holds is read: its Item then waits
    /// for its clone, which the Tie `All` makes (no note, no "Settings, Hosts").
    #[test]
    fn an_issue_request_of_a_repository_no_machine_holds_is_read() {
        let patch = take(&waiting(), &request_doc("issue", None, "acme/web#3"));
        assert!(
            patch.work.iter().any(|work| matches!(work, Work::ReadRequest { key, .. } if key.repo.as_str() == "acme/web")),
            "{:?}",
            patch.work
        );
    }

    /// P5-R38, the Skip path: with no clone on any machine, a request that names no repository
    /// says to name it, never "a clone folder in Settings, Hosts".
    #[test]
    fn a_request_with_no_clone_anywhere_and_no_repository_asks_to_name_it() {
        let doc = request_doc("text", None, "the api times out");
        let inbox = BTreeMap::from([(inbox_id(REQUEST), doc.clone())]);
        let patch = taken(in_context(&now(), &[], |ctx| {
            take_request(
                &waiting(),
                &inbox,
                &inbox_id(REQUEST),
                &doc,
                ctx,
                BoardCommit::Landed,
            )
        }));
        assert_eq!(
            rejected_with(&patch),
            "no repository is connected yet: name it in the request as owner/name"
        );
    }

    #[test]
    fn a_request_waits_untaken_without_a_live_boarded_run() {
        let doc = request_doc("text", None, "the api times out");
        let mut stopped = waiting();
        if let Some(run) = stopped.workspace.last_mut() {
            run.state = BatchState::Closed;
        }
        let mut booting = waiting();
        if let Some(run) = booting.workspace.last_mut() {
            run.state = BatchState::Booting;
        }
        assert_eq!(
            take_at(&HudState::default(), &doc, BoardCommit::Landed),
            None
        );
        assert_eq!(take_at(&stopped, &doc, BoardCommit::Landed), None);
        assert_eq!(take_at(&booting, &doc, BoardCommit::Awaited), None);
        assert!(take_at(&booting, &doc, BoardCommit::Landed).is_some());
    }

    /// The read's row of acme/demo#101, in `class`.
    fn key_101() -> IssueKey {
        IssueKey {
            repo: RepoName::new("acme/demo").unwrap(),
            number: 101,
        }
    }

    fn row_101(class: Class) -> Row {
        let repo = RepoName::new("acme/demo").unwrap();
        Row {
            id: ItemId::of_issue(&repo, 101),
            key: Some(IssueKey { repo, number: 101 }),
            n: 101,
            class,
            why: None,
            unblocks: None,
            fields: BoardFields::default(),
            pr: None,
            prs: Vec::new(),
            title: "Invoices".to_owned(),
            updated_at: None,
            brief: String::new(),
            assignees: Vec::new(),
            others: Vec::new(),
            parent: None,
            blockers: Vec::new(),
            labels: Vec::new(),
            unfinished: None,
            review: None,
        }
    }

    fn read(state: &HudState, doc: &InboxDoc, outcome: &Result<Row, String>) -> Option<Patch> {
        let inbox = BTreeMap::from([(inbox_id(REQUEST), doc.clone())]);
        in_context(&now(), &site_clones(), |ctx| {
            request_read(
                state,
                &inbox,
                (&inbox_id(REQUEST), &key_101()),
                outcome,
                None,
                ctx,
            )
        })
    }

    #[test]
    fn a_read_issue_becomes_a_hud_item_and_is_rated() {
        let doc = request_doc("issue", None, "acme/demo#101");
        let patch = read(&waiting(), &doc, &Ok(row_101(Class::Todo))).unwrap();
        assert_eq!(
            outcome(&patch),
            (Some(NOW), None, Some("acme-demo-101"), None)
        );
        let state = patch.state.unwrap();
        let made = &state.items[&item_id("acme-demo-101")];
        assert_eq!(
            (made.source.as_str(), made.class, made.n.clone()),
            ("hud", Class::Todo, ItemNumber::Int(101))
        );
        assert_eq!(made.history.values().collect::<Vec<_>>(), [REQUESTED]);
        assert_eq!(
            patch.work,
            [Work::Rate {
                item: item_id("acme-demo-101"),
                subject: RatingSubject::Issue(IssueKey {
                    repo: RepoName::new("acme/demo").unwrap(),
                    number: 101
                }),
            }]
        );
    }

    #[test]
    fn a_read_issue_that_is_closed_known_or_unreadable_is_rejected() {
        let doc = request_doc("issue", None, "acme/demo#101");
        let closed = read(&waiting(), &doc, &Ok(row_101(Class::Done))).unwrap();
        assert_eq!(rejected_with(&closed), "acme/demo#101 is closed");
        let mut known = waiting();
        known
            .items
            .insert(item_id("acme-demo-101"), item("acme/demo", 101, "todo"));
        let second = read(&known, &doc, &Ok(row_101(Class::Todo))).unwrap();
        assert_eq!(rejected_with(&second), "already an Item: acme-demo-101");
        let failed = read(
            &waiting(),
            &doc,
            &Err("acme/demo#101 is not readable with this token".to_owned()),
        )
        .unwrap();
        assert_eq!(
            rejected_with(&failed),
            "acme/demo#101 is not readable with this token"
        );
    }

    #[test]
    fn a_read_for_a_withdrawn_or_done_request_commits_nothing() {
        let state = waiting();
        let gone = in_context(&now(), &site_clones(), |ctx| {
            request_read(
                &state,
                &BTreeMap::new(),
                (&inbox_id(REQUEST), &key_101()),
                &Ok(row_101(Class::Todo)),
                None,
                ctx,
            )
        });
        assert_eq!(gone, None);
        let mut rejected = request_doc("issue", None, "acme/demo#101");
        rejected.take(&now(), Some("already an Item: acme-demo-101".to_owned()));
        assert_eq!(read(&state, &rejected, &Ok(row_101(Class::Todo))), None);
    }

    fn repo(text: &str) -> RepoName {
        RepoName::new(text).unwrap()
    }

    /// A clone of `repo` in the folder `folder`.
    fn clone(repo: &str, folder: &str) -> CloneCandidate {
        CloneCandidate {
            repo: self::repo(repo),
            folder: folder.to_owned(),
            host: crate::domain::HostName::new("local").unwrap(),
        }
    }

    fn clones() -> Vec<CloneCandidate> {
        vec![
            clone("acme/api", "api"),
            clone("acme/web", "web"),
            clone("globex/docs", "docs"),
        ]
    }

    /// Board 4.1's FAILS: a link whose read failed notes "No access: <the code host's reason>",
    /// once, though a restart reads it again (R13).
    #[test]
    fn a_failed_link_read_notes_no_access_once() {
        let id = inbox_id("1793534400040-addWork-a");
        let doc: InboxDoc = serde_json::from_value(json!({
            "kind": "addWork", "refs": ["acme/secret#5"], "hold": false,
            "items": ["acme-secret-5"], "at": NOW, "doneAt": NOW, "note": null
        }))
        .unwrap();
        let failed: Result<Row, String> =
            Err("acme/secret#5 is not readable with this token".to_owned());
        let secret_5 = IssueKey {
            repo: RepoName::new("acme/secret").unwrap(),
            number: 5,
        };
        let read = |inbox: &BTreeMap<InboxId, InboxDoc>| {
            in_context(&now(), &site_clones(), |ctx| {
                request_read(
                    &waiting(),
                    inbox,
                    (&id, &secret_5),
                    &failed,
                    Some(false),
                    ctx,
                )
            })
        };
        let inbox = BTreeMap::from([(id.clone(), doc)]);
        let noted = read(&inbox).unwrap();
        let InboxDoc::AddWork { note, items, .. } = &noted.inbox[&id] else {
            panic!("{noted:?}");
        };
        assert_eq!(
            note.as_deref(),
            Some("No access: acme/secret#5 is not readable with this token")
        );
        // Fix round 2, I3b: the take listed the link in `items`; its failed read takes it out,
        // so a doc whose every link failed made no Item.
        assert!(items.is_empty(), "{items:?}");
        assert_eq!(
            read(&noted.inbox),
            None,
            "the same reason is not written twice"
        );
    }

    /// Fix round 2, I3b, the real shape: the take lists both links in `items`; the read of a
    /// closed issue takes its link out, the other link's stays.
    #[test]
    fn a_closed_link_leaves_its_docs_items() {
        let id = inbox_id("1793534400040-addWork-a");
        let doc: InboxDoc = serde_json::from_value(json!({
            "kind": "addWork", "refs": ["acme/demo#101", "acme/demo#45"], "hold": false,
            "at": NOW, "doneAt": null, "note": null
        }))
        .unwrap();
        let taken = super::take_add_work(&waiting(), &id, &doc, &now());
        let inbox = taken.inbox.clone();
        let InboxDoc::AddWork { items, .. } = &inbox[&id] else {
            panic!();
        };
        assert_eq!(items, &[item_id("acme-demo-101"), item_id("acme-demo-45")]);
        let key_45 = IssueKey {
            repo: RepoName::new("acme/demo").unwrap(),
            number: 45,
        };
        let mut closed = row_101(Class::Done);
        closed.id = item_id("acme-demo-45");
        closed.key = Some(key_45.clone());
        closed.n = 45;
        let read = in_context(&now(), &site_clones(), |ctx| {
            request_read(
                &waiting(),
                &inbox,
                (&id, &key_45),
                &Ok(closed),
                Some(false),
                ctx,
            )
        })
        .unwrap();
        let InboxDoc::AddWork { items, note, .. } = &read.inbox[&id] else {
            panic!();
        };
        assert_eq!(items, &[item_id("acme-demo-101")]);
        assert_eq!(note.as_deref(), Some("acme/demo#45 is closed"));
    }

    /// Fix round 1, I2: the user dismisses a noted Add work doc (one link was no issue) while
    /// its other link is read: the read still lands as its loose Item, held as the doc asked.
    #[test]
    fn a_link_read_lands_after_its_doc_is_dismissed() {
        let id = inbox_id("1793534400040-addWork-a");
        let doc: InboxDoc = serde_json::from_value(json!({
            "kind": "addWork", "refs": ["acme/demo#101", "the login page"], "hold": true,
            "at": NOW, "doneAt": null, "note": null
        }))
        .unwrap();
        let taken = super::take_add_work(&waiting(), &id, &doc, &now());
        let noted = &taken.inbox[&id];
        assert!(noted.may_withdraw(), "noted at once: {noted:?}");
        let [Work::ReadRequest { hold, .. }] = taken.work.as_slice() else {
            panic!("{:?}", taken.work);
        };
        assert_eq!(*hold, Some(true));
        // Dismissed: the inbox no longer holds the doc when the read lands.
        let landed = in_context(&now(), &site_clones(), |ctx| {
            request_read(
                &waiting(),
                &BTreeMap::new(),
                (&id, &key_101()),
                &Ok(row_101(Class::Todo)),
                *hold,
                ctx,
            )
        })
        .unwrap();
        let item = &landed.state.unwrap().items[&item_id("acme-demo-101")];
        assert!(item.held_for_yes && item.batch.is_none(), "{item:?}");
        // A failed read of a dismissed doc has nothing to note.
        let failed = in_context(&now(), &site_clones(), |ctx| {
            request_read(
                &waiting(),
                &BTreeMap::new(),
                (&id, &key_101()),
                &Err("no access".to_owned()),
                *hold,
                ctx,
            )
        });
        assert_eq!(failed, None);
    }

    #[test]
    fn a_bare_name_matches_only_a_whole_word() {
        let cases = [
            ("the api times out", RepoMatch::One(repo("acme/api"))),
            ("The API times out", RepoMatch::One(repo("acme/api"))),
            ("fix the api.", RepoMatch::One(repo("acme/api"))),
            ("(api) is slow", RepoMatch::One(repo("acme/api"))),
            ("the apis time out", RepoMatch::None),
            ("a rapid fix", RepoMatch::None),
            ("the api-gateway is down", RepoMatch::None),
            ("my_api is down", RepoMatch::None),
            ("api.v2 is down", RepoMatch::None),
            ("the web app is blank", RepoMatch::One(repo("acme/web"))),
            ("the webapp is blank", RepoMatch::None),
            ("update docs/README", RepoMatch::One(repo("globex/docs"))),
            ("update mydocs/README", RepoMatch::None),
            ("", RepoMatch::None),
        ];
        for (text, expected) in cases {
            assert_eq!(match_repo(text, &clones()), expected, "{text:?}");
        }
    }

    #[test]
    fn a_folder_name_matches_as_a_whole_word_too() {
        let clones = [clone("acme/api", "backend")];
        assert_eq!(
            match_repo("the backend times out", &clones),
            RepoMatch::One(repo("acme/api"))
        );
        assert_eq!(
            match_repo("the backends time out", &clones),
            RepoMatch::None
        );
    }

    #[test]
    fn owner_slash_name_wins_over_a_bare_name() {
        let cases = [
            (
                "acme/api: the web app calls it",
                RepoMatch::One(repo("acme/api")),
            ),
            (
                "see ACME/Web, not the api",
                RepoMatch::One(repo("acme/web")),
            ),
            (
                "https://github.com/acme/api/blob/main/src/web.rs",
                RepoMatch::One(repo("acme/api")),
            ),
            // `acme/api-gateway` is not `acme/api`; its bare `api` is no whole word either.
            ("acme/api-gateway is down", RepoMatch::None),
        ];
        for (text, expected) in cases {
            assert_eq!(match_repo(text, &clones()), expected, "{text:?}");
        }
    }

    #[test]
    fn two_clones_named_in_the_text_are_several() {
        assert_eq!(
            match_repo("the web app calls the api", &clones()),
            RepoMatch::Several(vec![repo("acme/api"), repo("acme/web")])
        );
        assert_eq!(
            match_repo("acme/web and acme/api", &clones()),
            RepoMatch::Several(vec![repo("acme/api"), repo("acme/web")])
        );
        // Two hosts' clones of one repository are one match.
        let twice = [clone("acme/api", "api"), clone("acme/api", "api-copy")];
        assert_eq!(
            match_repo("the api", &twice),
            RepoMatch::One(repo("acme/api"))
        );
        // One name two repositories share is several.
        let shared = [clone("acme/docs", "docs"), clone("globex/docs", "docs")];
        assert_eq!(
            match_repo("the docs", &shared),
            RepoMatch::Several(vec![repo("acme/docs"), repo("globex/docs")])
        );
    }

    #[test]
    fn candidates_put_the_scopes_repositories_first_and_stop_at_five() {
        let clones: Vec<CloneCandidate> = [
            "acme/a", "acme/b", "acme/c", "acme/d", "acme/e", "acme/f", "acme/g",
        ]
        .iter()
        .map(|name| clone(name, name.split_once('/').unwrap().1))
        .collect();
        let names = |scope: &Source, state: &HudState| -> Vec<String> {
            candidates(scope, state, &clones)
                .iter()
                .map(ToString::to_string)
                .collect()
        };
        // A list's repositories are the ones it names; then the most Items (a request's
        // count), then clone order.
        let list = Source::List {
            refs: vec!["acme/f#1".to_owned(), "acme/g#2".to_owned()],
        };
        let requested = state(
            vec![
                ("acme-c-req-1", request("acme/c", 1, "Add a column")),
                ("acme-e-req-1", request("acme/e", 1, "Add a row")),
                ("acme-e-req-2", request("acme/e", 2, "Add a cell")),
            ],
            vec![],
        );
        assert_eq!(
            names(&list, &requested),
            ["acme/f", "acme/g", "acme/e", "acme/c", "acme/a"]
        );

        // A project's repositories are those of the Items its read found (`source:
        // "board"`), never a request's, however many Items it has (Ruling B-T12d).
        let project = Source::Iteration {
            project: "acme/7".to_owned(),
            query: None,
            view: None,
        };
        let read = state(
            vec![
                ("acme-c-1", item("acme/c", 1, "todo")),
                ("acme-d-1", item("acme/d", 1, "todo")),
                ("acme-d-2", item("acme/d", 2, "done")),
                ("acme-e-req-1", request("acme/e", 1, "Add a row")),
                ("acme-e-req-2", request("acme/e", 2, "Add a cell")),
                ("acme-e-req-3", request("acme/e", 3, "Add a cell")),
            ],
            vec![],
        );
        assert_eq!(
            names(&project, &read),
            ["acme/d", "acme/c", "acme/e", "acme/a", "acme/b"]
        );
    }

    #[test]
    fn issue_ref_reads_hash_n_owner_repo_n_and_a_url() {
        let at = |repo: Option<&str>, n: u32| {
            Some(IssueRef {
                repo: repo.map(self::repo),
                n,
            })
        };
        let cases = [
            ("#12", at(None, 12)),
            (" #12 ", at(None, 12)),
            ("acme/demo#12", at(Some("acme/demo"), 12)),
            (
                "https://github.com/acme/demo/issues/12",
                at(Some("acme/demo"), 12),
            ),
            (
                "https://github.com/acme/demo/issues/12/",
                at(Some("acme/demo"), 12),
            ),
            (
                "https://github.com/acme/demo/issues/12#issuecomment-9",
                at(Some("acme/demo"), 12),
            ),
            (
                "github.com/Acme/my.repo/issues/7",
                at(Some("Acme/my.repo"), 7),
            ),
            ("12", None),
            ("#", None),
            ("#0", None),
            ("#12 and #13", None),
            ("acme/../x#3", None),
            // The patterns take these; `RepoName` refuses the `..` half (Ruling T2).
            ("acme/..#3", None),
            ("../demo#3", None),
            ("https://github.com/acme/../issues/3", None),
            ("https://github.com/acme/demo/pull/12", None),
            ("https://gitlab.com/acme/demo/issues/12", None),
            ("#99999999999", None),
            ("fix the login", None),
        ];
        for (text, expected) in cases {
            assert_eq!(issue_ref(text), expected, "{text:?}");
        }
    }
}
