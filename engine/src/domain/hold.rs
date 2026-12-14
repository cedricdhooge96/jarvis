//! The On Hold rules of the start step (spec §3, Start step 8; D9): which
//! Items go On Hold, the history line each move leaves, and the `confirm` a held Item whose
//! blockers closed gets. The move itself is I/O (`work/`); what it came to travels back as a
//! [`HoldMove`], and `rules` writes its line at commit time. Whether a repository's cards
//! move at all is its Setup's (`ResolvedSetup::moves_cards`), the hold word its board words'.
//!
//! A Worker that names another repository (` | repo: `) drafts the issue its blocker needs
//! above its `BLOCKED:` line (a `New issue:` line, a `Title:` line, the body: [`issue_draft`],
//! issue #151). The proposal's card shows that issue under `Issue to open:` and its Yes opens
//! exactly that text; a Worker with no draft gets Jarvis's note of the reason ([`status_note`])
//! on the card, so the user sees what is filed before it is filed.
//!
//! Known gap: the lines are written with the board's commit, so a Run stopped while it moves
//! cards leaves the cards it already moved without a history line.

use std::collections::BTreeMap;

use super::HudState;
use super::answers::answers;
use super::board::{HELD_BLOCKERS_CLOSED, IssueKey, Row, StatusWords};
use super::carry::{CarryMode, ON_HOLD_UNTIL};
use super::github::{Opened, WriteOutcome};
use super::guard;
use super::ids::{InboxId, ItemId, QuestionId, RepoName, Timestamp};
use super::inbox::InboxDoc;
use super::item::{Class, Item};
use super::question::{Question, YesNo};
use super::repo_asks::taken_answer_doc;

/// What came of one Item's On Hold move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoldOutcome {
    /// GitHub set the Status.
    Moved,
    /// The write guard logged the move and sent nothing.
    Guarded,
    /// The board has no `Status` field, or no option named the hold word (Ruling T10a).
    NoSuchStatus,
    /// GitHub did not apply it, with its reason.
    Refused(String),
    /// Not sent: no blocker is linked (an On Hold proposal's every link refused). A card at
    /// the hold word with no blocker is the user's own hold to the board, which would skip
    /// the Item and never link it again.
    NotLinked,
    /// Not sent: the workspace is paused (P3 Task 5). The rules hand the move out as a
    /// [`crate::domain::Work::HoldCard`], which the pause holds until Resume.
    Paused,
}

/// One Item's On Hold move: the Item, the hold word, why it waits, and what came of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldMove {
    /// The Item.
    pub item: ItemId,
    /// The Status it was to get: its Setup's hold word.
    pub hold: String,
    /// Why it waits: its row's `why` (the blocker it names).
    pub why: String,
    /// What came of it.
    pub outcome: HoldOutcome,
}

impl HoldMove {
    /// The line the Item's history gets.
    #[must_use]
    pub(crate) fn history_line(&self) -> String {
        match &self.outcome {
            HoldOutcome::Moved => moved_line(&self.why),
            HoldOutcome::Guarded => format!("would move to On Hold: {}", self.why),
            HoldOutcome::NoSuchStatus => {
                format!("cannot move to {}: the board has no such Status", self.hold)
            }
            HoldOutcome::Refused(reason) => format!("cannot move to {}: {reason}", self.hold),
            HoldOutcome::NotLinked => format!("not moved to {}: no blocker is linked", self.hold),
            HoldOutcome::Paused => format!("moves to {} after Resume: {}", self.hold, self.why),
        }
    }
}

/// Whether `row` goes On Hold: a `blocked` or `chained` Item that waits on an open blocker,
/// whose Status is not the hold word yet.
#[must_use]
pub(crate) fn needs_hold(row: &Row, words: &StatusWords) -> bool {
    matches!(row.class, Class::Blocked | Class::Chained)
        && !row.blockers.is_empty()
        && row.fields.status.as_deref() != Some(words.hold.as_str())
}

/// Whether the probe watches `row`'s blockers (issue #30): a `blocked` or `chained` Item that
/// waits on an open blocker, whatever its card's Status and whether or not its Setup moves
/// cards; the poll watches a card at the hold word besides.
#[must_use]
pub(crate) fn watches_its_blockers(row: &Row) -> bool {
    matches!(row.class, Class::Blocked | Class::Chained) && !row.blockers.is_empty()
}

/// The `confirm` each held Item whose blockers all closed gets, "The blockers of #<n> are
/// closed. Continue #<n>?", asked at `now`. Its id is `next_id` of the Item
/// (`asked::next_question_id`, `<item id>-<k>`). An Item that has such a `confirm` among
/// `questions` that no taken answer doc in `inbox` answers yet (a clarify leaves it open) is
/// not asked again (Ruling B-T4c):
/// a new start carries the earlier one with the Item's rating. In [`CarryMode::Live`] (the
/// same Run read again: a resume, a poll's change) an answered one is not asked again
/// either: the answer stands for the Run that asked it (D13). Its answer is
/// `answers::take_answer`'s.
#[must_use]
pub(crate) fn continue_questions(
    rows: &[Row],
    questions: &BTreeMap<QuestionId, Question>,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
    next_id: &mut dyn FnMut(&ItemId) -> QuestionId,
    mode: CarryMode,
) -> Vec<(QuestionId, Question)> {
    let asked: Vec<&ItemId> = questions
        .iter()
        .filter(|(id, question)| {
            is_continue(question) && (mode == CarryMode::Live || !answered(id, question, inbox))
        })
        .filter_map(|(_, question)| question.item())
        .collect();
    rows.iter()
        .filter(|row| held_with_blockers_closed(row) && !asked.contains(&&row.id))
        .map(|row| {
            let id = next_id(&row.id);
            (id, continue_question(&row.id, &row.n.to_string(), now))
        })
        .collect()
}

/// Whether `row` is a held Item whose blockers all closed: one to ask to continue.
#[must_use]
pub(crate) fn held_with_blockers_closed(row: &Row) -> bool {
    row.class == Class::Blocked && row.why.as_deref() == Some(HELD_BLOCKERS_CLOSED)
}

/// Whether `question` is the `confirm` to continue a held Item whose blockers closed.
#[must_use]
pub(crate) fn is_continue(question: &Question) -> bool {
    matches!(question, Question::Confirm { evidence, .. } if evidence == HELD_BLOCKERS_CLOSED)
}

/// Whether a taken `answer` doc in `inbox` answers the Question `id` as it was asked. One
/// not taken yet waits for this very commit (Ruling B-T7c), and the Question it answers
/// stays open until it is taken. A clarify answer picks no option: the Question stays open
/// (issue #14).
pub(super) fn answered(
    id: &QuestionId,
    question: &Question,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> bool {
    inbox.values().any(|doc| {
        doc.done_at().is_some()
            && !matches!(doc, InboxDoc::Answer { clarify: true, .. })
            && answers(doc, id, question)
    })
}

// The On Hold proposal (Plan 2C, Task 9; spec §7, D25 widened by 2C-U11 and 2C-U12):
// anything found blocking an Item not `done`/`skipped` asks "put On Hold?", and its Yes
// links each blocker, opens one when none has an issue, moves the card and comments.

/// What leads the `evidence` of every On Hold proposal ([`is_proposal`]).
const PROPOSAL_EVIDENCE: &str = "On Hold proposal";

/// The `evidence` of a proposal from the rating's `dependsOn`.
const DEPENDS_ON_EVIDENCE: &str = "On Hold proposal: the rating's dependsOn names open issues";

/// What leads the `evidence` of a proposal from a Worker's `BLOCKED:` line, before its reason.
const WORKER_EVIDENCE: &str = "On Hold proposal: the Worker reported BLOCKED: ";

/// Why a proposal recommends Yes (issue #25).
const PROPOSAL_WHY: &str =
    "Its work cannot go on until what it waits on is done, and Jarvis asks to continue it then.";

/// Why the continue `confirm` recommends Yes (issue #25).
const CONTINUE_WHY: &str = "Nothing it waited on is open now.";

/// The `next` of an Item while its rating's `dependsOn` is read
/// (`rules::Work::ReadDepends`): the dispatch holds it, and a resumed Board commit sends
/// a read the engine died in again.
pub(crate) const DEPENDS_READING: &str = "checking its dependsOn";

/// The `next` of an Item between the proposal's Yes and the writes' result: the dispatch
/// holds it.
pub(crate) const PUTTING_ON_HOLD: &str = "putting On Hold";

/// The `next` of an Item whose On Hold writes the engine died in, while a resumed Board
/// commit's check reads what of them landed (`rules::Work::CheckHold`): nothing is sent
/// again on a guess. The dispatch holds it.
pub(crate) const HOLD_CHECKING: &str = "checking what of its On Hold writes landed";

/// The `next` of an Item whose check of the On Hold writes the engine died in did not read:
/// what landed is not known, so nothing is sent; `retry` checks again.
pub(crate) const HOLD_INTERRUPTED: &str =
    "could not check what of its On Hold writes landed; `retry` checks again";

/// The marker line that ends the On Hold comment and a new blocking issue's body: a check
/// after a restart finds them by it ([`commented_before`]), as the hand-off's (2C-U14).
const HOLD_MARKER: &str = "<!-- jarvis: on hold -->";

/// The `next` of an Item whose move and comment both failed; `retry` sends them again.
pub(crate) const COULD_NOT_HOLD: &str = "could not put the Item On Hold; `retry` sends it again";

/// The history line of a new issue's link the write guard held: it has no number.
const WOULD_LINK_NEW: &str = "would link the new issue";

/// The note of a `retry` of an Item On Hold with every write landed.
pub(crate) const IS_ON_HOLD: &str = "the Item is On Hold";

/// The note of a `retry` while an Item's On Hold writes are in flight.
pub(crate) const HOLD_IN_FLIGHT: &str = "its On Hold writes are in flight";

/// The note of a message to an Item with no Worker session while it waits on its On Hold
/// step ([`holds_the_item`]): no Worker starts on its branch then.
pub(crate) const WAITS_ON_HOLD_STEP: &str = "the Item waits on its On Hold step";

/// What found an Item blocked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockerSource {
    /// Its rating's `dependsOn` names open issues.
    DependsOn,
    /// Its Worker ended on `BLOCKED: <reason>` (Task 10).
    Worker(String),
}

impl BlockerSource {
    /// The reason a new blocking issue's text comes from: a Worker's, else none.
    #[must_use]
    pub(crate) fn reason(&self) -> &str {
        match self {
            Self::Worker(reason) => reason,
            Self::DependsOn => "",
        }
    }
}

/// What a check of an Item's On Hold writes read after a restart
/// (`rules::WorkOutcome::HoldChecked`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldFound {
    /// Whether the marked On Hold comment is on its issue ([`commented_before`]).
    pub commented: bool,
    /// Its issue's `blockedBy`, each with whether it is open.
    pub blocked_by: Vec<(IssueKey, bool)>,
    /// Whether its card shows the hold word.
    pub at_hold: bool,
}

/// The comment the On Hold writes post: the `draft`, a blank line, and [`HOLD_MARKER`].
#[must_use]
pub(crate) fn comment_body(draft: &str) -> String {
    format!("{}\n\n{HOLD_MARKER}", draft.trim_end())
}

/// Whether the On Hold comment is on the issue already: a comment by `me` whose last
/// non-empty line is [`HOLD_MARKER`].
#[must_use]
pub(crate) fn commented_before(comments: &[super::github::IssueComment], me: &str) -> bool {
    super::github::marked(comments, me, HOLD_MARKER)
}

/// A blocking issue, as the poll read it: its repository, number and node id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueRef {
    /// Its repository.
    pub repo: RepoName,
    /// Its number.
    pub number: u32,
    /// Its GraphQL node id.
    pub id: String,
}

impl IssueRef {
    /// Its key.
    #[must_use]
    pub(crate) fn key(&self) -> IssueKey {
        IssueKey {
            repo: self.repo.clone(),
            number: self.number,
        }
    }
}

/// What blocks an Item: the open issues found, or, with none, the repository a new one opens
/// in (2C-U12, Task 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Blockers {
    /// What found them.
    pub source: BlockerSource,
    /// The open blocking issues.
    pub open: Vec<IssueRef>,
    /// With none open, the repository a new blocking issue opens in.
    pub open_in: Option<RepoName>,
    /// The repository the Worker named (` | repo: `) that cannot be read or has issues off:
    /// the new issue opens in the Item's own instead, and the proposal says why (Ruling
    /// 2C-P10); or, beside open issues found, the repository whose named issues did not
    /// read and were left out, which the proposal names too.
    pub unreadable: Option<RepoName>,
}

impl Blockers {
    /// Whether there is nothing to propose: no open issue, and none to open.
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.open.is_empty() && self.open_in.is_none()
    }
}

/// A blocking issue to open (2C-U12): its repository, title and body.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewIssue {
    /// The repository it opens in.
    pub repo: RepoName,
    /// Its title.
    pub title: String,
    /// Its body.
    pub body: String,
}

/// The writes of an On Hold proposal's Yes, or of a `retry` of the halves that failed: the
/// poll runs them in this order (a new issue, each link, the move, the comment).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HoldOrder {
    /// The Item.
    pub item: ItemId,
    /// Its issue.
    pub key: IssueKey,
    /// The blockers to link.
    pub blockers: Vec<IssueKey>,
    /// The blocking issue to open, then link.
    pub new_issue: Option<NewIssue>,
    /// Whether to move the card to the hold word.
    pub card: bool,
    /// Why it waits, for the move's line ("blocked by #5").
    pub why: String,
    /// The comment to post.
    pub draft: Option<String>,
    /// Whether a blocker's link landed before (a `retry`'s order): the move and the comment
    /// then run whatever this order's links come to.
    pub linked_before: bool,
}

impl HoldOrder {
    /// This order once its node ids read `closed` (the blockers closed since the Yes): each
    /// dropped from the links and from the move's `why`, the rest still sent. None when every
    /// blocker it links closed and none landed before, with no issue to open: then nothing
    /// is written.
    #[must_use]
    pub(crate) fn after_reads(&self, closed: &[IssueKey]) -> Option<Self> {
        let open: Vec<IssueKey> = self
            .blockers
            .iter()
            .filter(|key| !closed.contains(key))
            .cloned()
            .collect();
        if !closed.is_empty() && open.is_empty() && !self.linked_before && self.new_issue.is_none()
        {
            return None;
        }
        let mut order = self.clone();
        if open.len() < self.blockers.len() {
            let gone: Vec<String> = closed
                .iter()
                .map(|key| ref_text(self.key.repo.as_str(), key))
                .collect();
            if let Some(refs) = self.why.strip_prefix("blocked by ") {
                let kept: Vec<&str> = refs
                    .split(", ")
                    .filter(|r| !gone.iter().any(|g| g == r))
                    .collect();
                if !kept.is_empty() {
                    order.why = format!("blocked by {}", kept.join(", "));
                }
            }
            order.draft = self
                .draft
                .as_deref()
                .map(|draft| without_refs(draft, &gone));
        }
        order.blockers = open;
        Some(order)
    }

    /// Whether a blocker is linked (sent, or held by the write guard) once this order's
    /// `linked` came back, now or before.
    fn links_landed(&self, linked: &[(IssueKey, Result<WriteOutcome, String>)]) -> bool {
        self.linked_before || linked.iter().any(|(_, outcome)| outcome.is_ok())
    }

    /// Whether the card moves, once this order's `linked` came back: a move it asks for, with
    /// a blocker linked, now or before.
    #[must_use]
    pub(crate) fn moves_the_card(
        &self,
        linked: &[(IssueKey, Result<WriteOutcome, String>)],
    ) -> bool {
        self.card && self.links_landed(linked)
    }

    /// Whether the comment is posted, once this order's `linked` came back: a comment it
    /// asks for, with a blocker linked, now or before (a comment that names a blocker no
    /// link shows would say what the issue does not).
    #[must_use]
    pub(crate) fn comments(&self, linked: &[(IssueKey, Result<WriteOutcome, String>)]) -> bool {
        self.draft.is_some() && self.links_landed(linked)
    }
}

/// Why the comment of an order with no blocker linked is not posted
/// ([`HoldOrder::comments`]).
pub(crate) const COMMENT_NOT_LINKED: &str = "no blocker is linked";

/// The comment `draft` ("On Hold until <refs> close: …", [`proposal`]'s) without the refs of
/// `gone` (blockers closed since the Yes); as it is when none of its refs is left.
fn without_refs(draft: &str, gone: &[String]) -> String {
    let Some(rest) = draft.strip_prefix("On Hold until ") else {
        return draft.to_owned();
    };
    let Some((refs, verb, tail)) = [" close: ", " closes: "].iter().find_map(|verb| {
        rest.split_once(verb)
            .map(|(refs, tail)| (refs, *verb, tail))
    }) else {
        return draft.to_owned();
    };
    let kept: Vec<&str> = refs
        .split(", ")
        .filter(|r| !gone.iter().any(|g| g == r))
        .collect();
    if kept.is_empty() || kept.len() == refs.split(", ").count() {
        return draft.to_owned();
    }
    let (verb, tail) = if kept.len() == 1 {
        (
            " closes: ",
            tail.replacen("depends on them.", "depends on it.", 1),
        )
    } else {
        (verb, tail.to_owned())
    };
    format!("On Hold until {}{verb}{tail}", kept.join(", "))
}

/// What an On Hold order's writes came to, each half that ran with its outcome.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HoldWrites {
    /// The blockers that closed before the writes: then nothing was written.
    pub closed: Vec<IssueKey>,
    /// The new issue: its repository, and what GitHub did.
    pub opened: Option<(RepoName, Result<Opened, String>)>,
    /// Each link (a new issue the guard held is number 0), and what GitHub did.
    pub linked: Vec<(IssueKey, Result<WriteOutcome, String>)>,
    /// The move.
    pub moved: Option<HoldMove>,
    /// The comment.
    pub commented: Option<Result<WriteOutcome, String>>,
}

/// What a proposal asked, read back from its `confirm`: the blockers it names, the
/// repository a new issue opens in, and what found them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposed {
    /// The blocking issues it names.
    pub blockers: Vec<IssueKey>,
    /// The repository a new blocking issue opens in.
    pub open_in: Option<RepoName>,
    /// What found them.
    pub source: BlockerSource,
    /// The comment Yes posts.
    pub draft: Option<String>,
    /// The text of the issue Yes opens in `open_in`, read back from the card's evidence
    /// (issue #151); none for a proposal asked before the card showed it.
    pub issue: Option<IssueText>,
}

/// How a blocker of an Item in `item_repo` is written: `#<m>` in the Item's own repository,
/// else `<owner/name>#<m>`.
#[must_use]
fn ref_text(item_repo: &str, key: &IssueKey) -> String {
    if key.repo.as_str().eq_ignore_ascii_case(item_repo) {
        format!("#{}", key.number)
    } else {
        format!("{}#{}", key.repo, key.number)
    }
}

/// The blockers of an Item in `item_repo`, as one text: "#5, acme/api#9".
#[must_use]
pub(crate) fn refs_text(item_repo: &str, keys: &[IssueKey]) -> String {
    keys.iter()
        .map(|key| ref_text(item_repo, key))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The open blockers among `numbers` of the Item `item` (its rating's `dependsOn`, read in
/// its own repository, Ruling 2C-P5), in their order, each once: `nodes` (by number, the
/// node id and whether it is open) holds those the token can read. Never the Item itself, a
/// closed issue, one that did not resolve, nor one already in its `linked` (`blockedBy`).
#[must_use]
pub(crate) fn open_blockers(
    item: &IssueKey,
    numbers: &[u32],
    nodes: &BTreeMap<u32, (String, bool)>,
    linked: &[IssueKey],
) -> Vec<IssueRef> {
    let mut open: Vec<IssueRef> = Vec::new();
    for &number in numbers {
        let key = IssueKey {
            repo: item.repo.clone(),
            number,
        };
        if number == item.number
            || linked.contains(&key)
            || open.iter().any(|known| known.number == number)
        {
            continue;
        }
        if let Some((id, true)) = nodes.get(&number) {
            open.push(IssueRef {
                repo: item.repo.clone(),
                number,
                id: id.clone(),
            });
        }
    }
    open
}

/// The On Hold proposal of `item` (`item_id`), asked at `now`: "<title>: put #<n> On Hold
/// until #<m>, #<k>?" for the open `blockers` (one `confirm` naming all, 2C-U3), or "<title>:
/// put #<n> On Hold and open an issue in <owner/name>?" with none (2C-U12). `Yes`/`No`; its
/// `draft` the comment Yes posts; its `evidence` [`PROPOSAL_EVIDENCE`] and what found them
/// (a Worker's reason too). Its id is the Item's next (`asked::next_question_id`).
#[must_use]
pub(crate) fn proposal(
    item: &Item,
    item_id: &ItemId,
    blockers: &Blockers,
    now: &Timestamp,
) -> Question {
    let keys: Vec<IssueKey> = blockers.open.iter().map(IssueRef::key).collect();
    let refs = refs_text(&item.repo, &keys);
    let n = &item.n;
    let (question, waits) = match (&blockers.open_in, keys.is_empty()) {
        (Some(repo), true) => (
            format!(
                "{}: put #{n} On Hold and open an issue in {repo}?",
                item.title
            ),
            format!("a new issue in {repo}"),
        ),
        _ => (
            format!("{}: put #{n} On Hold until {refs}?", item.title),
            refs.clone(),
        ),
    };
    let (close, it) = if keys.len() > 1 {
        ("close", "them")
    } else {
        ("closes", "it")
    };
    let (evidence, draft) = match &blockers.source {
        BlockerSource::DependsOn => (
            DEPENDS_ON_EVIDENCE.to_owned(),
            format!("On Hold until {waits} {close}: this issue depends on {it}."),
        ),
        BlockerSource::Worker(reason) => {
            let mut evidence = match (&blockers.unreadable, &blockers.open_in) {
                (Some(named), Some(repo)) => format!(
                    "{WORKER_EVIDENCE}{reason}\n{named} cannot be read: the issue opens in {repo}"
                ),
                (Some(named), None) => format!(
                    "{WORKER_EVIDENCE}{reason}\n{named} cannot be read: its issues are left out"
                ),
                (None, _) => format!("{WORKER_EVIDENCE}{reason}"),
            };
            // Issue #151: the card shows the issue Yes opens, before anything is filed.
            if blockers.open_in.is_some() && keys.is_empty() {
                let issue = issue_text(item, reason);
                evidence = format!("{evidence}{ISSUE_EVIDENCE}{}\n{}", issue.title, issue.body);
            }
            (evidence, format!("On Hold until {waits} {close}: {reason}"))
        }
    };
    Question::yes_no(
        item_id,
        question,
        evidence,
        Some(draft),
        YesNo::Yes.because(PROPOSAL_WHY),
        now,
    )
}

/// Whether `question` is an On Hold proposal: a `confirm` whose `evidence` starts with
/// [`PROPOSAL_EVIDENCE`] (a Worker's names its reason after it).
#[must_use]
pub(crate) fn is_proposal(question: &Question) -> bool {
    matches!(question, Question::Confirm { evidence, .. } if evidence.starts_with(PROPOSAL_EVIDENCE))
}

/// What the proposal `question` of an Item in `item_repo` asked ([`proposal`]'s words read
/// back); none for another Question.
#[must_use]
pub(crate) fn proposed(question: &Question, item_repo: &RepoName) -> Option<Proposed> {
    let Question::Confirm {
        question: text,
        evidence,
        draft,
        ..
    } = question
    else {
        return None;
    };
    if !is_proposal(question) {
        return None;
    }
    let text = text.strip_suffix('?').unwrap_or(text);
    // The reason is the evidence's first line: a fallback's why goes on the next.
    let source = match evidence.strip_prefix(WORKER_EVIDENCE) {
        Some(reason) => BlockerSource::Worker(reason.lines().next().unwrap_or("").to_owned()),
        None => BlockerSource::DependsOn,
    };
    let (blockers, open_in) =
        if let Some((_, repo)) = text.rsplit_once(" On Hold and open an issue in ") {
            (Vec::new(), Some(RepoName::new(repo).ok()?))
        } else {
            let (_, refs) = text.rsplit_once(" On Hold until ")?;
            let keys = refs
                .split(", ")
                .map(|blocker| issue_ref(blocker, item_repo))
                .collect::<Option<Vec<_>>>()?;
            (keys, None)
        };
    Some(Proposed {
        blockers,
        open_in,
        source,
        draft: draft.clone(),
        issue: issue_of(evidence),
    })
}

/// The issue `#<m>` (in `item_repo`) or `<owner/name>#<m>` names.
fn issue_ref(text: &str, item_repo: &RepoName) -> Option<IssueKey> {
    let (repo, number) = text.trim().rsplit_once('#')?;
    let repo = if repo.is_empty() {
        item_repo.clone()
    } else {
        RepoName::new(repo).ok()?
    };
    Some(IssueKey {
        repo,
        number: number.parse().ok()?,
    })
}

/// The title and body of an issue a blocker needs ([`issue_text`], [`issue_draft`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueText {
    /// Its title: one line, the issue's own.
    pub title: String,
    /// Its body, without Jarvis's footer.
    pub body: String,
}

/// The line that opens the issue a Worker drafts above its `BLOCKED:` line (issue #151); its
/// next line is `Title: <title>`, the lines after it are the body.
pub(crate) const ISSUE_MARK: &str = "New issue:";

/// What leads a title in a `Title:` line of [`ISSUE_MARK`]'s block.
const TITLE_MARK: &str = "Title:";

/// The most characters of a drafted issue's title: GitHub's own limit.
const TITLE_MAX: usize = 256;

/// What leads the issue a proposal's Yes opens in its card's `evidence`: its title on the
/// same line, its body on the lines after.
const ISSUE_EVIDENCE: &str = "\nIssue to open: ";

/// The issue a Worker drafted in `message` (its last message, ending on `BLOCKED:`): the
/// block after the last [`ISSUE_MARK`] line, up to that end line. None without a block, with
/// no `Title:` line right after the mark, or with no body.
#[must_use]
pub(crate) fn issue_draft(message: &str) -> Option<IssueText> {
    let lines: Vec<&str> = message.lines().collect();
    let last = lines.iter().rposition(|line| !line.trim().is_empty())?;
    let end = if lines[last].trim().starts_with("BLOCKED:") {
        last
    } else {
        lines.len()
    };
    let at = lines[..end]
        .iter()
        .rposition(|line| line.trim() == ISSUE_MARK)?;
    let mut rest = lines[at + 1..end]
        .iter()
        .copied()
        .skip_while(|line| line.trim().is_empty());
    let title = rest.next()?.trim().strip_prefix(TITLE_MARK)?.trim();
    let body = rest.collect::<Vec<_>>().join("\n").trim().to_owned();
    (!title.is_empty() && !body.is_empty()).then(|| IssueText {
        title: at_a_word(title, TITLE_MAX),
        body,
    })
}

/// The issue [`ISSUE_EVIDENCE`] leads in a proposal's `evidence`, read back.
fn issue_of(evidence: &str) -> Option<IssueText> {
    let (_, issue) = evidence.split_once(ISSUE_EVIDENCE)?;
    let (title, body) = issue.split_once('\n')?;
    Some(IssueText {
        title: title.to_owned(),
        body: body.trim().to_owned(),
    })
}

/// The most characters of the reason a status note's title carries.
const TITLE_CHARS: usize = 80;

/// `text` when it has at most `max` characters; else its first `max` cut back to the last
/// whole word, without trailing punctuation, and "…".
fn at_a_word(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let head: String = text.chars().take(max).collect();
    let cut = head
        .rsplit_once(char::is_whitespace)
        .map_or(head.as_str(), |(words, _)| words);
    format!(
        "{}…",
        cut.trim_end_matches(|c: char| c.is_whitespace() || c.is_ascii_punctuation())
    )
}

/// The issue a proposal for `item`'s Worker's `BLOCKED: <reason>` shows and its Yes opens:
/// the Worker's own draft (issue #151, [`issue_draft`] of the message its Worker kept), else,
/// for a Worker that wrote none, Jarvis's note of the reason ([`status_note`]).
fn issue_text(item: &Item, reason: &str) -> IssueText {
    item.worker
        .as_ref()
        .and_then(|worker| issue_draft(worker.last_message.as_deref()?))
        .unwrap_or_else(|| status_note(item, reason))
}

/// Jarvis's own note of why `item` is blocked, for a Worker that drafted no issue: titled
/// "Blocks <owner/name>#<n>: <the reason's first sentence, cut at a word to at most 80
/// characters, with …>", its body the reason.
fn status_note(item: &Item, reason: &str) -> IssueText {
    let sentence = reason
        .split_inclusive(". ")
        .next()
        .unwrap_or(reason)
        .trim()
        .trim_end_matches('.');
    let short = at_a_word(sentence, TITLE_CHARS);
    IssueText {
        title: format!("Blocks {}#{}: {short}", item.repo, item.n),
        body: reason.to_owned(),
    }
}

/// The blocking issue a proposal's Yes opens in `repo` for Item `item` (2C-U12): the text
/// `issue` the card showed (an old proposal's: none, then [`status_note`] of `reason`), and
/// "Found by the Worker on <owner/name>#<n>.".
#[must_use]
fn new_issue(item: &Item, reason: &str, repo: &RepoName, issue: Option<&IssueText>) -> NewIssue {
    let IssueText { title, body } = issue.cloned().unwrap_or_else(|| status_note(item, reason));
    NewIssue {
        repo: repo.clone(),
        title,
        body: format!(
            "{body}\n\nFound by the Worker on {}#{}.\n\n{HOLD_MARKER}",
            item.repo, item.n
        ),
    }
}

/// A Worker's `BLOCKED: <reason>` line, read for what blocks its Item (Task 10, 2C-U11): the
/// reason, the broken repository the Worker named, and the issues the reason names.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedLine {
    /// The reason, without its ` | repo: ` part.
    pub reason: String,
    /// The repository after ` | repo: `, kept only under the Item's owner (Ruling 2C-P10).
    pub repo: Option<RepoName>,
    /// The issues the reason names, each once: `#<m>` in the Item's repository,
    /// `<owner/name>#<m>` kept only under the Item's owner (Review Focus 4).
    pub issues: Vec<IssueKey>,
}

/// The separator of a `BLOCKED:` line's broken repository, as D29's ` | recommended: `.
const REPO_PART: &str = " | repo: ";

/// What a Worker's `BLOCKED: <reason>` (`reason` as `WorkerResult::parse` reads it) of an
/// Item in `item_repo` names ([`BlockedLine`]): the ` | repo: ` part split off at its last
/// place, then each `#<m>` and `<owner/name>#<m>` word of the reason. A ref or a repository
/// of another owner (case aside), or one that is no `owner/name`, is dropped.
#[must_use]
pub(crate) fn blocked_line(reason: &str, item_repo: &RepoName) -> BlockedLine {
    let owner = |repo: &RepoName| {
        repo.as_str()
            .split_once('/')
            .map(|(owner, _)| owner.to_ascii_lowercase())
    };
    let ours = |repo: &RepoName| owner(repo) == owner(item_repo);
    let (reason, repo) = match reason.rsplit_once(REPO_PART) {
        Some((reason, repo)) => (
            reason.trim(),
            RepoName::new(repo.trim()).ok().filter(|repo| ours(repo)),
        ),
        None => (reason.trim(), None),
    };
    let mut issues: Vec<IssueKey> = Vec::new();
    for word in reason.split_whitespace() {
        let word = word.trim_matches(|c: char| !(c.is_ascii_alphanumeric() || "#/_.-".contains(c)));
        let Some((repo, number)) = word.rsplit_once('#') else {
            continue;
        };
        let digits: String = number.chars().take_while(char::is_ascii_digit).collect();
        let (Ok(number), true) = (digits.parse::<u32>(), digits.len() == number.len()) else {
            continue;
        };
        let repo = if repo.is_empty() {
            item_repo.clone()
        } else {
            match RepoName::new(repo) {
                Ok(repo) if ours(&repo) => repo,
                _ => continue,
            }
        };
        let key = IssueKey { repo, number };
        if number > 0 && !issues.contains(&key) {
            issues.push(key);
        }
    }
    BlockedLine {
        reason: reason.to_owned(),
        repo,
        issues,
    }
}

/// What leads the `next` of an Item whose Worker ended on `BLOCKED:` while the poll reads
/// what blocks it (`rules::Work::ReadBlocker`), before the Worker's whole reason.
pub(crate) const CHECKING_BLOCKER: &str = "checking the blocker: ";

/// The `next` of an Item while what its Worker's `BLOCKED: <reason>` names is read: a
/// resumed Board commit reads `reason` back from it ([`checking_reason`]) and sends the read
/// again.
#[must_use]
pub(crate) fn checking_blocker(reason: &str) -> String {
    format!("{CHECKING_BLOCKER}{reason}")
}

/// The Worker's whole `BLOCKED:` reason a [`checking_blocker`] `next` holds; none for any
/// other `next`.
#[must_use]
pub(crate) fn checking_reason(next: &str) -> Option<&str> {
    next.strip_prefix(CHECKING_BLOCKER)
}

/// The history line of an Item whose Worker's blocker did not read: the proposal is not
/// asked, and the Worker's `BLOCKED:` goes as a No does.
#[must_use]
pub(crate) fn could_not_read_blocker(reason: &str) -> String {
    format!("could not read the blocker: {reason}")
}

/// The text of the resume that continues a held Worker (2C-U13) once the blockers `refs`
/// closed and the user said Yes.
#[must_use]
pub(crate) fn continue_after_hold(refs: &str) -> String {
    if refs.is_empty() {
        "The blockers are closed: continue your work on this branch.".to_owned()
    } else {
        format!("The blockers {refs} are closed: continue your work on this branch.")
    }
}

/// The `confirm` "The blockers of #<n> are closed. Continue #<n>?" of Item `item` (number
/// `n`), asked at `now` (1b's, [`continue_questions`]).
#[must_use]
pub fn continue_question(item: &ItemId, n: &str, now: &Timestamp) -> Question {
    Question::yes_no(
        item,
        format!("The blockers of #{n} are closed. Continue #{n}?"),
        HELD_BLOCKERS_CLOSED.to_owned(),
        None,
        YesNo::Yes.because(CONTINUE_WHY),
        now,
    )
}

/// The history line of a blocker linked (`r` as [`ref_text`] writes it).
#[must_use]
fn linked(r: &str) -> String {
    format!("linked {r}")
}

/// The history line of a blocker link the write guard held.
#[must_use]
fn would_link(r: &str) -> String {
    format!("would link {r}")
}

/// The history line of a blocker link GitHub refused.
#[must_use]
fn could_not_link(r: &str, reason: &str) -> String {
    format!("could not link {r}: {reason}")
}

/// The history line of a new blocking issue the write guard held.
#[must_use]
fn would_open(repo: &RepoName) -> String {
    format!("would open an issue in {repo}")
}

/// The history line of a new blocking issue GitHub opened.
#[must_use]
pub(crate) fn opened(repo: &RepoName, k: u32) -> String {
    format!("opened #{k} in {repo}")
}

/// The history line of a new blocking issue GitHub refused.
#[must_use]
fn could_not_open(repo: &RepoName, reason: &str) -> String {
    format!("could not open an issue in {repo}: {reason}")
}

/// The `next` of an Item On Hold until `refs` close.
#[must_use]
pub(crate) fn on_hold_until(refs: &str) -> String {
    format!("{ON_HOLD_UNTIL}{refs}")
}

/// The history line of a blocker (`r` as [`ref_text`] writes it) that closed between the
/// Yes and its link: it is not linked.
#[must_use]
fn closed_before(r: &str) -> String {
    format!("{r} closed before the On Hold writes: not linked")
}

/// The history line of a check of the On Hold writes that did not read.
#[must_use]
pub(crate) fn could_not_check(reason: &str) -> String {
    format!("could not check its On Hold writes: {reason}")
}

/// The history line of a new blocking issue in `repo` that a check after a restart cannot
/// find: one opened but not linked is not found again (no read names an issue by its
/// marker for certain), so none is opened again, never a second on a guess.
#[must_use]
pub(crate) fn not_opened_again(repo: &RepoName) -> String {
    format!(
        "an issue in {repo} may have opened before the engine stopped: not opened again; \
         link it by hand if it did"
    )
}

/// The history line of an Item whose `dependsOn` did not read: the Item goes on, no number
/// guessed (Ruling 2C-P5).
#[must_use]
pub(crate) fn could_not_read_depends(reason: &str) -> String {
    format!("could not read its dependsOn: {reason}")
}

/// The history line of the blockers a proposal names.
#[must_use]
pub(crate) fn blockers_found(refs: &str) -> String {
    format!("blockers found: {refs}")
}

/// The lead of the line a Worker's `BLOCKED: <reason>` writes, before its reason.
pub(crate) const BLOCKED_LINE: &str = "blocked: ";

/// The reason of `item`'s newest [`BLOCKED_LINE`].
#[must_use]
pub(crate) fn last_blocked_reason(item: &Item) -> Option<&str> {
    item.history
        .values()
        .rev()
        .find_map(|line| line.strip_prefix(BLOCKED_LINE))
}

/// Whether `next` holds an Item for its On Hold step: its `dependsOn` read, its writes in
/// flight, or writes that failed or that the engine died in. The dispatch holds it.
#[must_use]
pub(crate) fn holds_the_item(next: &str) -> bool {
    matches!(
        next,
        DEPENDS_READING | PUTTING_ON_HOLD | HOLD_CHECKING | HOLD_INTERRUPTED | COULD_NOT_HOLD
    )
}

/// Whether `next` says the batch put the Item On Hold, or is on its way: what the carry keeps
/// over a `todo` or `resume` row (`carry::blocked_by_the_batch`).
#[must_use]
pub(crate) fn held_by_the_batch(next: &str) -> bool {
    next.starts_with(ON_HOLD_UNTIL) || (holds_the_item(next) && next != DEPENDS_READING)
}

/// Item `id`'s proposals in `state`.
fn proposals_of<'a>(
    state: &'a HudState,
    id: &'a ItemId,
) -> impl Iterator<Item = (&'a QuestionId, &'a Question)> {
    state
        .questions
        .iter()
        .filter(move |(_, question)| is_proposal(question) && question.item() == Some(id))
}

/// Whether Item `id` has an On Hold proposal in `state`, open or answered: the Board commit
/// reads its `dependsOn` only when it has none.
#[must_use]
pub(crate) fn proposed_before(state: &HudState, id: &ItemId) -> bool {
    proposals_of(state, id).next().is_some()
}

/// The ids of Item `id`'s open proposals (no answer taken, a clarify aside): one holds the
/// dispatch (2C-U2), and a new one replaces them.
#[must_use]
pub(crate) fn open_proposals(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Vec<QuestionId> {
    proposals_of(state, id)
        .filter(|(qid, question)| !answered(qid, question, inbox))
        .map(|(qid, _)| qid.clone())
        .collect()
}

/// The ids of Item `id`'s open proposals from its Worker's `BLOCKED:` line: a Worker that
/// works again (a message's delivery, a working row) drops them, and their later answer is
/// superseded.
#[must_use]
pub(crate) fn open_worker_proposals(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Vec<QuestionId> {
    open_proposals(state, inbox, id)
        .into_iter()
        .filter(|qid| {
            state.questions.get(qid).is_some_and(|question| {
                matches!(question, Question::Confirm { evidence, .. }
                    if evidence.starts_with(WORKER_EVIDENCE))
            })
        })
        .collect()
}

/// `state` without Item `id`'s open Worker proposals ([`open_worker_proposals`]).
pub(crate) fn drop_worker_proposals(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) {
    for open in open_worker_proposals(state, inbox, id) {
        state.questions.remove(&open);
    }
}

/// Whether the user answered No (taken with no note) to a proposal of Item `id` for its
/// Worker's `BLOCKED: <reason>`: the same reason again (an Opus Worker after the Sonnet's
/// No) is not asked again.
#[must_use]
pub(crate) fn answered_no(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    reason: &str,
) -> bool {
    proposals_of(state, id).any(|(qid, question)| {
        let Question::Confirm { evidence, .. } = question else {
            return false;
        };
        let same = evidence
            .strip_prefix(WORKER_EVIDENCE)
            .and_then(|rest| rest.lines().next())
            == Some(reason);
        same && matches!(
            taken_answer_doc(qid, question, inbox),
            Some((_, InboxDoc::Answer { answer, .. })) if YesNo::read(answer) == Some(YesNo::No)
        )
    })
}

/// The blockers a held Item `item` (`id`) waited on, for the text that continues its Worker
/// ([`continue_after_hold`]): what its Yes'd proposal still names ([`HoldYes::waits_on`]),
/// else what its newest proposal named.
#[must_use]
pub(crate) fn held_refs(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
) -> String {
    // Only a held Worker reads this, and none lives under the write guard (Ruling 3B-P7):
    // a held write it would name was never sent.
    if let Some(yes) = hold_yes(state, inbox, id, item, false) {
        return yes.waits_on(item);
    }
    let Some(repo) = item.repo_name() else {
        return String::new();
    };
    proposals_of(state, id)
        .max_by_key(|(_, question)| question.asked_at().epoch_millis())
        .and_then(|(_, question)| proposed(question, &repo))
        .map(|asked| refs_text(&item.repo, &asked.blockers))
        .unwrap_or_default()
}

/// A proposal's Yes, read back: what the proposal asked, and when its answer was taken
/// (epoch ms): the Item's lines from then on are its writes'.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldYes {
    /// What the proposal asked.
    pub asked: Proposed,
    /// When its Yes was taken, epoch ms.
    pub since: u64,
    /// Whether the write guard is on now: a "would …" line of a half counts as landed only
    /// then (Ruling 3B-P3), so without the guard the held half is sent.
    pub guarded: bool,
}

impl HoldYes {
    /// The lines `item` got since the Yes that hold their step ([`guard::holds`]).
    fn lines<'a>(&self, item: &'a Item) -> Vec<&'a str> {
        item.history
            .range(self.since..)
            .map(|(_, line)| line.as_str())
            .filter(|line| guard::holds(line, self.guarded))
            .collect()
    }

    /// The blockers the Yes names that closed before a write linked them (a
    /// [`closed_before`] line each).
    fn closed(&self, item: &Item) -> Vec<IssueKey> {
        let lines = self.lines(item);
        self.asked
            .blockers
            .iter()
            .filter(|key| lines.contains(&closed_before(&ref_text(&item.repo, key)).as_str()))
            .cloned()
            .collect()
    }

    /// The number of the issue a write opened for it since the Yes ("opened #<k> in
    /// <owner/name>").
    fn opened(&self, item: &Item) -> Option<u32> {
        let repo = self.asked.open_in.as_ref()?;
        let suffix = format!(" in {repo}");
        self.lines(item).iter().rev().find_map(|line| {
            line.strip_prefix("opened #")?
                .strip_suffix(suffix.as_str())?
                .parse::<u32>()
                .ok()
        })
    }

    /// Whether `item` has a move to the hold word that landed since the Yes.
    fn moved(&self, item: &Item) -> bool {
        self.lines(item).iter().any(|line| {
            line.starts_with("moved to On Hold") || line.starts_with("would move to On Hold")
        })
    }

    /// Whether the hold of `item` is off: every blocker the Yes names closed before a link,
    /// no issue to open, no card moved. The Item goes on.
    fn released(&self, item: &Item) -> bool {
        self.asked.open_in.is_none()
            && !self.asked.blockers.is_empty()
            && self.closed(item).len() == self.asked.blockers.len()
            && !self.moved(item)
    }

    /// What `item` waits on: each blocker the Yes names that did not close first, and the
    /// issue a write opened for it ("a new issue in <owner/name>" when the write guard held
    /// it).
    #[must_use]
    pub(crate) fn waits_on(&self, item: &Item) -> String {
        let closed = self.closed(item);
        let mut refs: Vec<String> = self
            .asked
            .blockers
            .iter()
            .filter(|key| !closed.contains(key))
            .map(|key| ref_text(&item.repo, key))
            .collect();
        if let Some(repo) = &self.asked.open_in {
            match self.opened(item) {
                Some(number) => refs.push(ref_text(
                    &item.repo,
                    &IssueKey {
                        repo: repo.clone(),
                        number,
                    },
                )),
                None if self.lines(item).contains(&would_open(repo).as_str()) => {
                    refs.push(format!("a new issue in {repo}"));
                }
                None => {}
            }
        }
        refs.join(", ")
    }
}

/// Item `id`'s (`item`'s) newest proposal answered Yes (taken with no note) in `state`:
/// the hold a `retry` sends again, and what its writes' result names; `guarded` says
/// whether the write guard is on now ([`HoldYes::guarded`]).
#[must_use]
pub(crate) fn hold_yes(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
    guarded: bool,
) -> Option<HoldYes> {
    let (question, since) = proposals_of(state, id)
        .filter_map(|(qid, question)| {
            let (_, doc) = taken_answer_doc(qid, question, inbox)?;
            let InboxDoc::Answer { answer, .. } = doc else {
                return None;
            };
            if YesNo::read(answer) != Some(YesNo::Yes) {
                return None;
            }
            let at = u64::try_from(doc.done_at()?.epoch_millis()).ok()?;
            Some((question, at))
        })
        .max_by_key(|(_, at)| *at)?;
    let asked = proposed(question, &item.repo_name()?)?;
    Some(HoldYes {
        asked,
        since,
        guarded,
    })
}

/// What a `retry` of an Item On Hold does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HoldAgain {
    /// The halves that did not land, sent again.
    Order(HoldOrder),
    /// The check of what landed of writes the engine died in, read again (its issue).
    Check(IssueKey),
    /// Taken with this note, nothing else.
    Note(&'static str),
}

/// The `retry` of `item` (`id`), `blocked` by a proposal's Yes ([`held_by_the_batch`]), by
/// the history lines since that Yes: each half with no line that landed (sent, or held by
/// the write guard) is sent again: a link (not one whose blocker closed first), the new
/// issue (one already opened, "opened #<k> in <owner/name>", is linked instead, never
/// opened twice), the move, the comment (never a second). Writes in flight are
/// [`HOLD_IN_FLIGHT`] (a check of them too), all landed [`IS_ON_HOLD`]; a check that did
/// not read ([`HOLD_INTERRUPTED`]) is read again ([`HoldAgain::Check`]). A `blocked` or
/// `chained` Item the board's word took over (a link landed, so the board reads it) with a
/// write that failed since the Yes ("could not …") is sent its halves too. None for any
/// other Item. A half the write guard held ("would …") landed only while `guarded`.
#[must_use]
pub(crate) fn hold_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
    guarded: bool,
) -> Option<HoldAgain> {
    let next = item.next.as_deref().unwrap_or_default();
    match next {
        PUTTING_ON_HOLD | HOLD_CHECKING => return Some(HoldAgain::Note(HOLD_IN_FLIGHT)),
        HOLD_INTERRUPTED => return Some(HoldAgain::Check(item.issue_key()?)),
        _ => {}
    }
    let ours = item.class == Class::Blocked && held_by_the_batch(next);
    if !ours && !matches!(item.class, Class::Blocked | Class::Chained) {
        return None;
    }
    let yes = hold_yes(state, inbox, id, item, guarded)?;
    let again = halves_left(id, item, item.issue_key()?, &yes);
    if ours {
        return Some(again);
    }
    // The board's word took over: the `retry` is the hold's only for a half of its own that
    // failed and has not landed since (another step's "could not …" line, or a failure a
    // later `retry` fixed, leaves the `retry` to the Item's Worker).
    let failed = yes.lines(item).iter().any(|line| is_hold_failure(line));
    matches!(again, HoldAgain::Order(_))
        .then_some(again)
        .filter(|_| failed)
}

/// Whether `line` is a failure of an On Hold write half: a link, a new issue, the move, the
/// comment.
fn is_hold_failure(line: &str) -> bool {
    [
        "could not link ",
        "could not open an issue in ",
        "could not comment on #",
    ]
    .iter()
    .any(|lead| line.starts_with(lead))
        || line.starts_with("cannot move to ")
        || line.starts_with("not moved to ")
}

/// What a check of the On Hold writes of Item `id` (`item`, its issue `key`) after a restart
/// (`found`) commits by its proposal's Yes (`yes`): a line for each half that landed and has
/// none since the Yes (a blocker in its `blockedBy` linked; a new issue in `open_in` it
/// links, open and not proposed, opened and linked, else [`not_opened_again`]; the card at
/// the hold word moved; the marked comment posted), then what is left to send
/// ([`halves_left`]: never a second comment, never a second issue).
pub(crate) fn write_found(
    id: &ItemId,
    item: &mut Item,
    key: IssueKey,
    yes: &HoldYes,
    found: &HoldFound,
    now: &Timestamp,
) -> HoldAgain {
    let lines: Vec<String> = yes
        .lines(item)
        .iter()
        .map(|line| (*line).to_owned())
        .collect();
    let landed = |line: &str| lines.iter().any(|known| known == line);
    let mut new_lines: Vec<String> = Vec::new();
    let in_blocked_by = |blocker: &IssueKey| found.blocked_by.iter().any(|(key, _)| key == blocker);
    for blocker in &yes.asked.blockers {
        let r = ref_text(&item.repo, blocker);
        if in_blocked_by(blocker) && !landed(&linked(&r)) && !landed(&would_link(&r)) {
            new_lines.push(linked(&r));
        }
    }
    if let Some(repo) = &yes.asked.open_in
        && yes.opened(item).is_none()
        && !landed(&would_open(repo))
    {
        let new = found
            .blocked_by
            .iter()
            .find(|(key, open)| *open && key.repo == *repo && !yes.asked.blockers.contains(key));
        match new {
            Some((new, _)) => {
                new_lines.push(opened(repo, new.number));
                new_lines.push(linked(&ref_text(&item.repo, new)));
            }
            None => new_lines.push(not_opened_again(repo)),
        }
    }
    if found.at_hold && !yes.moved(item) {
        new_lines.push(moved_line(&why_of(&item.repo, &yes.asked)));
    }
    let number = key.number;
    if found.commented
        && !landed(&super::github::commented(number))
        && !landed(&super::github::would_comment(number))
    {
        new_lines.push(super::github::commented(number));
    }
    for line in new_lines {
        item.add_line(now, line);
    }
    halves_left(id, item, key, yes)
}

/// The history line of a card moved to the hold word, waiting `why`.
fn moved_line(why: &str) -> String {
    format!("moved to On Hold: {why}")
}

/// The halves of the hold `yes` of Item `id` (`item`, its issue `key`) that have no landed
/// line since the Yes ([`hold_again`]'s rule).
fn halves_left(id: &ItemId, item: &Item, key: IssueKey, yes: &HoldYes) -> HoldAgain {
    let lines = yes.lines(item);
    let landed = |done: &[String]| lines.iter().any(|line| done.iter().any(|d| d == line));
    let closed = yes.closed(item);
    let mut blockers: Vec<IssueKey> = Vec::new();
    let mut linked_before = false;
    for blocker in &yes.asked.blockers {
        let r = ref_text(&item.repo, blocker);
        if landed(&[linked(&r), would_link(&r)]) {
            linked_before = true;
        } else if !closed.contains(blocker) {
            blockers.push(blocker.clone());
        }
    }
    let mut new = None;
    if let Some(repo) = &yes.asked.open_in {
        match yes.opened(item) {
            Some(number) => {
                let opened = IssueKey {
                    repo: repo.clone(),
                    number,
                };
                if landed(&[linked(&ref_text(&item.repo, &opened))]) {
                    linked_before = true;
                } else {
                    blockers.push(opened);
                }
            }
            None if landed(&[would_open(repo)]) => {
                linked_before |= landed(&[WOULD_LINK_NEW.to_owned()]);
            }
            // Never a second issue on a guess.
            None if landed(&[not_opened_again(repo)]) => {}
            None => {
                new = Some(new_issue(
                    item,
                    yes.asked.source.reason(),
                    repo,
                    yes.asked.issue.as_ref(),
                ));
            }
        }
    }
    let card = !yes.moved(item);
    let draft = yes
        .asked
        .draft
        .as_deref()
        .filter(|_| {
            !landed(&[
                super::github::commented(key.number),
                super::github::would_comment(key.number),
            ])
        })
        .map(comment_body);
    if blockers.is_empty() && new.is_none() && !card && draft.is_none() {
        return HoldAgain::Note(IS_ON_HOLD);
    }
    HoldAgain::Order(HoldOrder {
        item: id.clone(),
        why: why_of(&item.repo, &yes.asked),
        key,
        blockers,
        new_issue: new,
        card,
        draft,
        linked_before,
    })
}

/// Why an Item in `item_repo` waits on `keys`, for the move's line: "blocked by #5, #7".
#[must_use]
fn blocked_by(item_repo: &str, keys: &[IssueKey]) -> String {
    format!("blocked by {}", refs_text(item_repo, keys))
}

/// Why an Item waits, for the move's line: "blocked by #5, #7", or by a new issue.
fn why_of(item_repo: &str, asked: &Proposed) -> String {
    match (&asked.open_in, asked.blockers.is_empty()) {
        (Some(repo), true) => format!("blocked by a new issue in {repo}"),
        _ => blocked_by(item_repo, &asked.blockers),
    }
}

/// The order a proposal's Yes sends for Item `id` (`item`, its issue `key`): every half.
#[must_use]
pub(crate) fn hold_order(id: &ItemId, item: &Item, key: IssueKey, asked: &Proposed) -> HoldOrder {
    let new_issue = asked
        .open_in
        .as_ref()
        .filter(|_| asked.blockers.is_empty())
        .map(|repo| new_issue(item, asked.source.reason(), repo, asked.issue.as_ref()));
    HoldOrder {
        item: id.clone(),
        key,
        blockers: asked.blockers.clone(),
        new_issue,
        card: true,
        why: why_of(&item.repo, asked),
        draft: asked.draft.as_deref().map(comment_body),
        linked_before: false,
    }
}

/// What the writes of an On Hold order (`writes`) commit on `item` at `now`, by its
/// proposal's Yes (`yes`): one history line per half that ran, a blocker that closed before
/// its link one too. While the Item waits on them ([`PUTTING_ON_HOLD`]): with every blocker
/// the Yes names closed first and no card moved, the hold is off and the Item goes on with
/// the Class it had at the Yes (`item.class_before_hold`; else `todo`, `in-review` with a
/// PR). Else it stays `blocked`, `next` "On Hold until <refs>" (what it still waits on) when
/// the move or the comment landed (sent, or held by the write guard, 2C-U5; a half a `retry`
/// did not send landed before), else [`COULD_NOT_HOLD`]; `retry` sends what failed. A
/// released Item whose Worker is `held` (2C-U13) stays `blocked` with no `next` and its
/// Class kept: true, its Worker is asked to continue (the continue `confirm`, whose Yes
/// resumes it), never replaced by a new one.
pub(crate) fn write_held(
    item: &mut Item,
    writes: &HoldWrites,
    yes: Option<&HoldYes>,
    now: &Timestamp,
) -> bool {
    let repo = item.repo.clone();
    let waits = item.next.as_deref() == Some(PUTTING_ON_HOLD);
    for key in &writes.closed {
        item.add_line(now, closed_before(&ref_text(&repo, key)));
    }
    // What this write names: the refs when no Yes'd proposal names them.
    let mut refs_here: Vec<String> = Vec::new();
    if let Some((repo_of, opened_new)) = &writes.opened {
        let line = match opened_new {
            Ok(Opened::Sent { number, .. }) => opened(repo_of, *number),
            Ok(Opened::Guarded) => {
                refs_here.push(format!("a new issue in {repo_of}"));
                would_open(repo_of)
            }
            Err(reason) => could_not_open(repo_of, reason),
        };
        item.add_line(now, line);
    }
    for (key, outcome) in &writes.linked {
        let r = ref_text(&repo, key);
        let line = match outcome {
            Ok(WriteOutcome::Guarded) if key.number == 0 => WOULD_LINK_NEW.to_owned(),
            Ok(WriteOutcome::Sent) => linked(&r),
            Ok(WriteOutcome::Guarded) => would_link(&r),
            Err(reason) => could_not_link(&r, reason),
        };
        if key.number != 0 {
            refs_here.push(r);
        }
        item.add_line(now, line);
    }
    // A `retry` sends only the halves that failed: one it did not send had landed.
    let mut landed = writes.moved.is_none() || writes.commented.is_none();
    if let Some(moved) = &writes.moved {
        landed |= matches!(moved.outcome, HoldOutcome::Moved | HoldOutcome::Guarded);
        item.add_line(now, moved.history_line());
    }
    if let (Some(outcome), Some(number)) = (&writes.commented, item.n.int()) {
        let line = match outcome {
            Ok(WriteOutcome::Sent) => super::github::commented(number),
            Ok(WriteOutcome::Guarded) => super::github::would_comment(number),
            Err(reason) => super::github::could_not_comment(number, reason),
        };
        landed |= outcome.is_ok();
        item.add_line(now, line);
    }
    if !waits {
        return false;
    }
    let released = match yes {
        Some(yes) => yes.released(item),
        // No Yes to read: the blockers closed and nothing else ran.
        None => {
            !writes.closed.is_empty()
                && writes.opened.is_none()
                && writes.linked.is_empty()
                && writes.moved.is_none()
                && writes.commented.is_none()
        }
    };
    if released && item.worker.as_ref().is_some_and(|worker| worker.held) {
        item.class = Class::Blocked;
        item.next = None;
        return true;
    }
    if released {
        // The Yes blocked it: it goes on with the Class it had then, else as its PR says.
        item.class = item
            .class_before_hold
            .take()
            .unwrap_or(if item.pr.is_some() {
                Class::InReview
            } else {
                Class::Todo
            });
        item.next = None;
        return false;
    }
    item.class = Class::Blocked;
    item.next = Some(if landed {
        let named = yes
            .map(|yes| yes.waits_on(item))
            .filter(|named| !named.is_empty());
        on_hold_until(&named.unwrap_or_else(|| refs_here.join(", ")))
    } else {
        COULD_NOT_HOLD.to_owned()
    });
    false
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::{HoldMove, HoldOutcome, continue_questions, needs_hold};
    use crate::domain::carry::CarryMode;
    use crate::domain::examples::at;
    use crate::domain::{
        Blocker, BoardFields, Class, ItemId, Question, QuestionId, RepoName, Row, StatusWords,
        Timestamp,
    };

    fn first_id(item: &ItemId) -> QuestionId {
        QuestionId::numbered(item.as_str(), 1)
    }

    fn row(n: u32, class: Class, why: &str, status: &str, waits: bool) -> Row {
        let repo = RepoName::new("acme/demo").unwrap();
        let blocker: Blocker = serde_json::from_value(json!({
            "number": 31, "state": "OPEN", "url": "https://github.com/acme/demo/issues/31",
            "repository": {"nameWithOwner": "acme/demo"},
            "assignees": {"nodes": [{"login": "reviewer-a"}]}
        }))
        .unwrap();
        Row {
            id: ItemId::of_issue(&repo, n),
            key: Some(crate::domain::IssueKey { repo, number: n }),
            n,
            class,
            why: Some(why.to_owned()),
            unblocks: None,
            fields: BoardFields {
                status: Some(status.to_owned()),
                ..BoardFields::default()
            },
            pr: None,
            prs: Vec::new(),
            title: format!("Issue {n}"),
            updated_at: None,
            brief: String::new(),
            assignees: Vec::new(),
            others: Vec::new(),
            parent: None,
            blockers: if waits { vec![blocker] } else { Vec::new() },
            labels: Vec::new(),
            unfinished: None,
            review: None,
        }
    }

    fn now() -> Timestamp {
        at("2026-11-01T12:00:00.000Z")
    }

    #[test]
    fn a_blocked_or_chained_item_on_an_open_blocker_goes_on_hold_once() {
        let words = StatusWords::default();
        let why = "blocked by acme/demo#31 (reviewer-a)";
        assert!(needs_hold(
            &row(15, Class::Blocked, why, "Todo", true),
            &words
        ));
        assert!(needs_hold(
            &row(16, Class::Chained, "after acme/demo#17", "Todo", true),
            &words
        ));
        assert!(
            !needs_hold(&row(15, Class::Blocked, why, "On Hold", true), &words),
            "already held"
        );
        assert!(!needs_hold(
            &row(21, Class::Blocked, "no local clone", "Todo", false),
            &words
        ));
        assert!(!needs_hold(&row(17, Class::Todo, "", "Todo", true), &words));
    }

    #[test]
    fn each_outcome_has_its_history_line() {
        let held = |outcome| HoldMove {
            item: ItemId::new("acme-demo-15").unwrap(),
            hold: "Paused".to_owned(),
            why: "after acme/demo#17".to_owned(),
            outcome,
        };
        assert_eq!(
            held(HoldOutcome::Moved).history_line(),
            "moved to On Hold: after acme/demo#17"
        );
        assert_eq!(
            held(HoldOutcome::Guarded).history_line(),
            "would move to On Hold: after acme/demo#17"
        );
        assert_eq!(
            held(HoldOutcome::NoSuchStatus).history_line(),
            "cannot move to Paused: the board has no such Status"
        );
        assert_eq!(
            held(HoldOutcome::Refused("no write access".to_owned())).history_line(),
            "cannot move to Paused: no write access"
        );
    }

    #[test]
    fn a_held_item_whose_blockers_closed_is_asked_to_continue() {
        let rows = [
            row(
                13,
                Class::Blocked,
                super::HELD_BLOCKERS_CLOSED,
                "On Hold",
                false,
            ),
            row(
                15,
                Class::Blocked,
                "blocked by acme/demo#31 (reviewer-a)",
                "Todo",
                true,
            ),
        ];
        let asked = continue_questions(
            &rows,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &now(),
            &mut first_id,
            CarryMode::NewBatch,
        );
        assert_eq!(asked.len(), 1);
        let (id, question) = &asked[0];
        assert_eq!(id.as_str(), "acme-demo-13-1");
        let Question::Confirm {
            item,
            question,
            options,
            asked_at,
            ..
        } = question
        else {
            panic!("{question:?}");
        };
        assert_eq!(item.as_ref().map(ItemId::as_str), Some("acme-demo-13"));
        assert_eq!(question, "The blockers of #13 are closed. Continue #13?");
        assert_eq!(options, &["Yes", "No"]);
        assert_eq!(asked_at, &now());
    }

    #[test]
    fn a_continue_question_takes_its_id_from_next_id_of_its_item() {
        let rows = [row(
            13,
            Class::Blocked,
            super::HELD_BLOCKERS_CLOSED,
            "On Hold",
            false,
        )];
        let mut asked_for = Vec::new();
        let again = continue_questions(
            &rows,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &now(),
            &mut |item| {
                asked_for.push(item.clone());
                QuestionId::numbered(item.as_str(), 2)
            },
            CarryMode::NewBatch,
        );
        assert_eq!(again[0].0.as_str(), "acme-demo-13-2");
        assert_eq!(asked_for, [ItemId::new("acme-demo-13").unwrap()]);
    }

    /// A carried continue confirm with a taken answer is answered and asked again; with a
    /// taken clarify answer (issue #14) it is still open, so it is not.
    #[test]
    fn a_clarified_continue_confirm_stays_open_and_is_not_asked_again() {
        let rows = [row(
            13,
            Class::Blocked,
            super::HELD_BLOCKERS_CLOSED,
            "On Hold",
            false,
        )];
        let asked_at = "2026-11-01T11:00:00.000Z";
        let carried: Question = serde_json::from_value(json!({
            "kind": "confirm", "item": "acme-demo-13", "question": "Continue #13?",
            "recommended": null, "evidence": super::HELD_BLOCKERS_CLOSED,
            "options": ["Yes", "No"], "draft": null, "askedAt": asked_at
        }))
        .unwrap();
        let questions = BTreeMap::from([(QuestionId::new("acme-demo-13-1").unwrap(), carried)]);
        let reply = |clarify: bool| {
            let doc: crate::domain::InboxDoc = serde_json::from_value(json!({
                "kind": "answer", "question": "acme-demo-13-1", "questionAskedAt": asked_at,
                "answer": "", "clarify": clarify, "attachments": [],
                "at": "2026-11-01T11:30:00.000Z", "doneAt": "2026-11-01T11:30:00.000Z",
                "note": null
            }))
            .unwrap();
            BTreeMap::from([(
                crate::domain::InboxId::new("1793532600000-answer-a1").unwrap(),
                doc,
            )])
        };
        let ask = |inbox| {
            continue_questions(
                &rows,
                &questions,
                &inbox,
                &now(),
                &mut first_id,
                CarryMode::NewBatch,
            )
        };
        let answered = ask(reply(false));
        assert_eq!(answered.len(), 1, "an answered confirm is asked again");
        let clarified = ask(reply(true));
        assert_eq!(clarified, Vec::new(), "a clarified one is still open");
    }

    /// The same Run read again (a resume, a poll's change: [`CarryMode::Live`]) keeps what
    /// an answer to its own continue confirm did: the Item is not asked again. A new Run
    /// asks it again ([`CarryMode::NewBatch`], above).
    #[test]
    fn in_live_mode_an_answered_continue_confirm_is_not_asked_again() {
        let rows = [row(
            13,
            Class::Blocked,
            super::HELD_BLOCKERS_CLOSED,
            "On Hold",
            false,
        )];
        let asked_at = "2026-11-01T11:00:00.000Z";
        let asked: Question = serde_json::from_value(json!({
            "kind": "confirm", "item": "acme-demo-13", "question": "Continue #13?",
            "recommended": null, "evidence": super::HELD_BLOCKERS_CLOSED,
            "options": ["Yes", "No"], "draft": null, "askedAt": asked_at
        }))
        .unwrap();
        let questions = BTreeMap::from([(QuestionId::new("acme-demo-13-1").unwrap(), asked)]);
        let answer: crate::domain::InboxDoc = serde_json::from_value(json!({
            "kind": "answer", "question": "acme-demo-13-1", "questionAskedAt": asked_at,
            "answer": "Yes", "attachments": [], "at": "2026-11-01T11:30:00.000Z",
            "doneAt": "2026-11-01T11:30:00.000Z", "note": null
        }))
        .unwrap();
        let inbox = BTreeMap::from([(
            crate::domain::InboxId::new("1793532600000-answer-a1").unwrap(),
            answer,
        )]);

        let live = continue_questions(
            &rows,
            &questions,
            &inbox,
            &now(),
            &mut first_id,
            CarryMode::Live,
        );
        let new_run = continue_questions(
            &rows,
            &questions,
            &inbox,
            &now(),
            &mut first_id,
            CarryMode::NewBatch,
        );

        assert_eq!(live, Vec::new());
        assert_eq!(new_run.len(), 1);
    }

    mod proposal {
        use std::collections::BTreeMap;

        use super::super::{
            BlockerSource, Blockers, IssueRef, is_proposal, open_blockers, proposal, proposed,
        };
        use crate::domain::carry::examples;
        use crate::domain::examples::at;
        use crate::domain::{IssueKey, ItemId, Question, RepoName, Timestamp};

        fn key(repo: &str, number: u32) -> IssueKey {
            IssueKey {
                repo: RepoName::new(repo).unwrap(),
                number,
            }
        }

        fn issue_ref(repo: &str, number: u32) -> IssueRef {
            IssueRef {
                repo: RepoName::new(repo).unwrap(),
                number,
                id: format!("I_{number}"),
            }
        }

        fn now() -> Timestamp {
            at("2026-11-06T12:00:00.000Z")
        }

        /// Review Focus 4: never the Item itself, a closed issue, one that did not resolve
        /// (the token cannot read it), one already in its `blockedBy`, nor a number twice.
        #[test]
        fn the_item_itself_a_closed_issue_and_a_linked_blocker_are_not_proposed() {
            let item = key("acme/demo", 6);
            let nodes = BTreeMap::from([
                (5, ("I_5".to_owned(), true)),
                (6, ("I_6".to_owned(), true)),
                (7, ("I_7".to_owned(), false)),
                (8, ("I_8".to_owned(), true)),
                (9, ("I_9".to_owned(), true)),
            ]);

            let open = open_blockers(
                &item,
                &[6, 5, 7, 8, 404, 9, 5],
                &nodes,
                &[key("acme/demo", 8)],
            );

            assert_eq!(
                open,
                vec![issue_ref("acme/demo", 5), issue_ref("acme/demo", 9)]
            );
        }

        /// A Worker's proposal names its reason after the evidence's lead (Task 10): it is a
        /// proposal by that lead, and reads back what it asked, a blocker of another
        /// repository too.
        #[test]
        fn a_proposal_reads_back_what_it_asked() {
            let item = examples::item("acme/demo", 6, "todo");
            let id = ItemId::new("acme-demo-6").unwrap();
            let blockers = Blockers {
                source: BlockerSource::Worker("waits for acme/api#3".to_owned()),
                open: vec![issue_ref("acme/demo", 5), issue_ref("acme/api", 3)],
                open_in: None,
                unreadable: None,
            };

            let asked = proposal(&item, &id, &blockers, &now());

            assert_eq!(
                asked.text(),
                "Issue 6: put #6 On Hold until #5, acme/api#3?"
            );
            assert!(is_proposal(&asked));
            let read = proposed(&asked, &RepoName::new("acme/demo").unwrap()).unwrap();
            assert_eq!(read.blockers, vec![key("acme/demo", 5), key("acme/api", 3)]);
            assert_eq!(read.open_in, None);
            assert_eq!(read.source, blockers.source);
            let other = Question::Confirm {
                item: Some(id),
                repo: None,
                question: "Continue #6?".to_owned(),
                recommended: None,
                why: None,
                evidence: "the blockers closed".to_owned(),
                options: vec!["Yes".to_owned(), "No".to_owned()],
                draft: None,
                items: None,
                window: None,
                asked_at: now(),
            };
            assert!(!is_proposal(&other));
        }

        #[test]
        fn the_hold_comment_is_found_by_its_marker() {
            use crate::domain::IssueComment;
            use crate::domain::research::REPORT_MARKER;
            let body = super::super::comment_body("On Hold until #5 closes.");
            assert!(body.ends_with(super::super::HOLD_MARKER));
            let by = |author: &str, body: &str| IssueComment {
                author: Some(author.to_owned()),
                body: body.to_owned(),
            };
            assert!(super::super::commented_before(
                &[by("Acme-Demo", &body)],
                "acme-demo"
            ));
            assert!(!super::super::commented_before(
                &[by("someone", &body)],
                "acme-demo"
            ));
            assert!(!super::super::commented_before(
                &[by("acme-demo", REPORT_MARKER)],
                "acme-demo"
            ));
        }

        #[test]
        fn the_new_issues_text_comes_from_the_reason() {
            let item = examples::item("acme/demo", 11, "todo");
            let repo = RepoName::new("acme/api").unwrap();

            let new = super::super::new_issue(
                &item,
                "The auth service returns 500 on login. It began after the deploy.",
                &repo,
                None,
            );

            assert_eq!(
                new.title,
                "Blocks acme/demo#11: The auth service returns 500 on login"
            );
            assert!(new.body.contains("Found by the Worker on acme/demo#11."));
            assert!(new.body.ends_with(super::super::HOLD_MARKER));
            assert_eq!(new.repo, repo);
        }

        /// Issue #151: the Worker's draft is the block after its last `New issue:` line, up
        /// to its `BLOCKED:` line.
        #[test]
        fn a_workers_issue_draft_is_the_block_above_its_blocked_line() {
            let message = "Notes.\n\nNew issue:\n\nTitle: GET /country answers 501\n\n## Cause\n\nIt returns 501.\n\n## Fix\n\nBuild it.\n\nBLOCKED: #5 waits for acme/api#3 | repo: acme/api\n";

            let draft = super::super::issue_draft(message).unwrap();

            assert_eq!(draft.title, "GET /country answers 501");
            assert_eq!(
                draft.body,
                "## Cause\n\nIt returns 501.\n\n## Fix\n\nBuild it."
            );
        }

        #[test]
        fn a_block_with_no_title_or_no_body_is_no_draft() {
            let draft = |text: &str| super::super::issue_draft(text);
            assert_eq!(draft("BLOCKED: waits"), None);
            assert_eq!(draft("New issue:\nno title line\nBLOCKED: waits"), None);
            assert_eq!(
                draft("New issue:\nTitle: only a title\nBLOCKED: waits"),
                None
            );
            assert_eq!(draft("New issue:\nTitle: \nbody\nBLOCKED: waits"), None);
        }

        /// A long title is cut at a word, as the status note's is, at GitHub's limit.
        #[test]
        fn a_drafts_title_is_cut_at_githubs_limit() {
            let long = "word ".repeat(80);
            let message = format!("New issue:\nTitle: {long}\nbody\nBLOCKED: waits");

            let draft = super::super::issue_draft(&message).unwrap();

            assert!(draft.title.chars().count() <= 257, "{}", draft.title);
            assert!(draft.title.ends_with("word…"), "{}", draft.title);
        }

        #[test]
        fn a_long_reasons_title_is_cut_at_a_word_with_an_ellipsis() {
            let item = examples::item("acme/demo", 19, "todo");
            let repo = RepoName::new("acme/geo").unwrap();
            // The real try's reason: one long sentence, cut mid-word at 80 characters.
            let reason = "acme/geo has not built GET /country (it answers 501, and its README says how a caller names the visitor is not decided yet)";

            let new = super::super::new_issue(&item, reason, &repo, None);

            assert_eq!(
                new.title,
                "Blocks acme/demo#19: acme/geo has not built GET /country (it answers 501, and its README says how a…"
            );
        }

        fn order(blockers: &[u32]) -> super::super::HoldOrder {
            super::super::HoldOrder {
                item: ItemId::new("acme-demo-6").unwrap(),
                key: key("acme/demo", 6),
                blockers: blockers.iter().map(|n| key("acme/demo", *n)).collect(),
                new_issue: None,
                card: true,
                why: super::super::blocked_by(
                    "acme/demo",
                    &[key("acme/demo", 5), key("acme/demo", 7)],
                ),
                draft: Some("On Hold until #5, #7 close.".to_owned()),
                linked_before: false,
            }
        }

        /// Fix round (Task 9, finding 1): a blocker closed since the Yes is dropped from the
        /// writes, the rest still run; only an order whose every blocker closed, with no link
        /// landed before, writes nothing.
        #[test]
        fn a_partly_closed_order_still_links_the_open_blockers() {
            let partly = order(&[5, 7]).after_reads(&[key("acme/demo", 5)]).unwrap();
            assert_eq!(partly.blockers, vec![key("acme/demo", 7)]);
            assert_eq!(partly.why, "blocked by #7");
            assert!(partly.card);
            assert!(partly.draft.is_some());

            assert_eq!(
                order(&[5, 7]).after_reads(&[key("acme/demo", 5), key("acme/demo", 7)]),
                None
            );
            let retried = super::super::HoldOrder {
                linked_before: true,
                ..order(&[7])
            };
            let rest = retried.after_reads(&[key("acme/demo", 7)]).unwrap();
            assert_eq!(rest.blockers, Vec::<IssueKey>::new(), "#5 linked before");
            assert!(rest.card && rest.draft.is_some());
            assert_eq!(order(&[5]).after_reads(&[]), Some(order(&[5])));
        }

        /// Re-review of the Task 9 fixes, minor 7: a blocker closed since the Yes leaves the
        /// comment too, which names only what the Item still waits on.
        #[test]
        fn a_partly_closed_order_drops_the_closed_blocker_from_the_comment() {
            let draft = |text: &str| super::super::comment_body(text);
            let depends = super::super::HoldOrder {
                draft: Some(draft(
                    "On Hold until #5, #7 close: this issue depends on them.",
                )),
                ..order(&[5, 7])
            };
            let partly = depends.after_reads(&[key("acme/demo", 5)]).unwrap();
            assert_eq!(
                partly.draft,
                Some(draft("On Hold until #7 closes: this issue depends on it."))
            );
            let worker = super::super::HoldOrder {
                draft: Some(draft("On Hold until #5, #7 close: the API is down")),
                ..order(&[5, 7])
            };
            let partly = worker.after_reads(&[key("acme/demo", 7)]).unwrap();
            assert_eq!(
                partly.draft,
                Some(draft("On Hold until #5 closes: the API is down"))
            );
        }

        /// Re-review of the Task 9 fixes, minor 7: the comment is posted only once a blocker
        /// is linked, as the card moves.
        #[test]
        fn the_comment_is_posted_only_once_a_blocker_is_linked() {
            use crate::domain::WriteOutcome;
            let refused = vec![(key("acme/demo", 5), Err("refused".to_owned()))];
            let sent = vec![(key("acme/demo", 5), Ok(WriteOutcome::Sent))];
            assert!(!order(&[5]).comments(&refused));
            assert!(order(&[5]).comments(&sent));
            let retried = super::super::HoldOrder {
                linked_before: true,
                ..order(&[7])
            };
            assert!(retried.comments(&refused), "#5 linked before");
            let no_draft = super::super::HoldOrder {
                draft: None,
                ..order(&[5])
            };
            assert!(!no_draft.comments(&sent));
        }

        /// Fix round (Task 9, finding 2): the card moves only once a blocker is linked: a card
        /// at the hold word with no blocker is the user's own hold to the board, so an Item
        /// whose every link was refused would be skipped and never linked again.
        #[test]
        fn the_card_moves_only_once_a_blocker_is_linked() {
            use crate::domain::WriteOutcome;
            let refused = vec![(key("acme/demo", 5), Err("refused".to_owned()))];
            let sent = vec![(key("acme/demo", 5), Ok(WriteOutcome::Sent))];
            let guarded = vec![(key("acme/demo", 0), Ok(WriteOutcome::Guarded))];

            assert!(!order(&[5]).moves_the_card(&refused));
            assert!(order(&[5]).moves_the_card(&sent));
            assert!(
                order(&[5]).moves_the_card(&guarded),
                "the guard held it: it landed"
            );
            let retried = super::super::HoldOrder {
                linked_before: true,
                ..order(&[7])
            };
            assert!(retried.moves_the_card(&refused), "#5 linked before");
            let no_card = super::super::HoldOrder {
                card: false,
                ..order(&[5])
            };
            assert!(!no_card.moves_the_card(&sent));
            assert_eq!(
                super::super::HoldMove {
                    item: ItemId::new("acme-demo-6").unwrap(),
                    hold: "On Hold".to_owned(),
                    why: "blocked by #5".to_owned(),
                    outcome: super::super::HoldOutcome::NotLinked,
                }
                .history_line(),
                "not moved to On Hold: no blocker is linked"
            );
        }

        fn repo(text: &str) -> RepoName {
            RepoName::new(text).unwrap()
        }

        /// Task 10: the ` | repo: ` part is split off the reason as D29's ` | recommended: `
        /// is; `#<m>` is in the Item's repository, `<owner/name>#<m>` as written, each once.
        #[test]
        fn blocked_line_splits_the_repo_and_reads_the_issue_refs() {
            let line = super::super::blocked_line(
                "the auth service returns 500 on login | repo: acme/api",
                &repo("acme/demo"),
            );
            assert_eq!(line.reason, "the auth service returns 500 on login");
            assert_eq!(line.repo, Some(repo("acme/api")));
            assert_eq!(line.issues, Vec::new());

            let line = super::super::blocked_line(
                "waits for acme/demo#5 to merge, and #7 (see #7). Not #x nor issue#",
                &repo("acme/demo"),
            );
            assert_eq!(line.repo, None);
            assert_eq!(line.issues, vec![key("acme/demo", 5), key("acme/demo", 7)]);
        }

        /// Ruling 2C-P10, Review Focus 4: another owner's ref and `repo:` are dropped (case
        /// aside: `ACME` is the Item's owner), and so is a `repo:` that is no repository.
        #[test]
        fn another_owners_ref_and_repo_are_dropped() {
            let line = super::super::blocked_line(
                "needs globex/api#3 and ACME/lib#4 | repo: globex/api",
                &repo("acme/demo"),
            );
            assert_eq!(line.reason, "needs globex/api#3 and ACME/lib#4");
            assert_eq!(line.repo, None);
            assert_eq!(line.issues, vec![key("acme/lib", 4)]);
            let line = super::super::blocked_line("down | repo: not a repo", &repo("acme/demo"));
            assert_eq!((line.reason.as_str(), line.repo), ("down", None));
            let line = super::super::blocked_line("down | repo: Acme/API", &repo("acme/demo"));
            assert_eq!(line.repo, Some(repo("acme/api")));
        }

        /// Ruling 2C-P10: a repository the Worker named that cannot be read is said in the
        /// evidence, on a line of its own after the reason, which reads back exactly.
        #[test]
        fn an_unreadable_repo_is_said_in_the_evidence_and_the_reason_reads_back() {
            let item = examples::item("acme/demo", 11, "todo");
            let id = ItemId::new("acme-demo-11").unwrap();
            let blockers = Blockers {
                source: BlockerSource::Worker("the auth service returns 500".to_owned()),
                open: Vec::new(),
                open_in: Some(repo("acme/demo")),
                unreadable: Some(repo("acme/api")),
            };

            let asked = proposal(&item, &id, &blockers, &now());

            assert_eq!(
                asked.text(),
                "Issue 11: put #11 On Hold and open an issue in acme/demo?"
            );
            let Question::Confirm { evidence, .. } = &asked else {
                panic!("{asked:?}");
            };
            assert!(
                evidence.contains("\nacme/api cannot be read: the issue opens in acme/demo"),
                "{evidence}"
            );
            let read = proposed(&asked, &repo("acme/demo")).unwrap();
            assert_eq!(read.source, blockers.source);
            assert_eq!(read.open_in, Some(repo("acme/demo")));
            // A Worker with no draft: the card shows Jarvis's note, which Yes opens.
            assert_eq!(
                read.issue,
                Some(super::super::IssueText {
                    title: "Blocks acme/demo#11: the auth service returns 500".to_owned(),
                    body: "the auth service returns 500".to_owned(),
                })
            );
        }

        /// A repository whose named issues did not read beside an open one found: the
        /// proposal names the open one, and the evidence the repository left out.
        #[test]
        fn a_left_out_repo_is_said_beside_the_open_blockers() {
            let item = examples::item("acme/demo", 12, "todo");
            let id = ItemId::new("acme-demo-12").unwrap();
            let blockers = Blockers {
                source: BlockerSource::Worker("needs acme/infra#3 and #5".to_owned()),
                open: vec![crate::domain::hold::IssueRef {
                    repo: repo("acme/demo"),
                    number: 5,
                    id: "I_5".to_owned(),
                }],
                open_in: None,
                unreadable: Some(repo("acme/infra")),
            };

            let asked = proposal(&item, &id, &blockers, &now());

            assert_eq!(asked.text(), "Issue 12: put #12 On Hold until #5?");
            let Question::Confirm { evidence, .. } = &asked else {
                panic!("{asked:?}");
            };
            assert!(
                evidence.ends_with("\nacme/infra cannot be read: its issues are left out"),
                "{evidence}"
            );
            let read = proposed(&asked, &repo("acme/demo")).unwrap();
            assert_eq!(read.source, blockers.source);
        }
    }

    #[test]
    fn the_on_hold_would_lines_hold_only_under_the_guard() {
        use super::{BlockerSource, HoldAgain, HoldFound, HoldYes, IS_ON_HOLD, Proposed};
        use crate::domain::IssueKey;

        let id = ItemId::new("acme-demo-15").unwrap();
        let key = |number| IssueKey {
            repo: RepoName::new("acme/demo").unwrap(),
            number,
        };
        let held = |guarded| {
            let mut item = crate::domain::carry::examples::item("acme/demo", 15, "blocked");
            let at = Timestamp::from_epoch_millis(2_000);
            item.add_line(&at, "would link #5".to_owned());
            item.add_line(&at, "would move to On Hold: blocked by #5".to_owned());
            item.add_line(&at, "would comment on #15".to_owned());
            let yes = HoldYes {
                asked: Proposed {
                    blockers: vec![key(5)],
                    open_in: None,
                    source: BlockerSource::DependsOn,
                    draft: Some("Waits on #5.".to_owned()),
                    issue: None,
                },
                since: 1_000,
                guarded,
            };
            let found = HoldFound {
                commented: false,
                blocked_by: Vec::new(),
                at_hold: false,
            };
            super::write_found(&id, &mut item, key(15), &yes, &found, &now())
        };

        assert_eq!(held(true), HoldAgain::Note(IS_ON_HOLD));
        let HoldAgain::Order(order) = held(false) else {
            panic!("without the guard the held halves are sent");
        };
        assert_eq!(order.blockers, vec![key(5)]);
        assert!(order.card);
        assert!(order.draft.is_some());
    }
}
