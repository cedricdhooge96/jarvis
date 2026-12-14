//! The flow file card (user-flow P4 Task 11, D18, board 3.8): a repository's
//! `.jarvis/flows.json` is offered, never applied by itself.
//!
//! - **The read** ([`read_work`], [`Work::ReadFlowFile`]): at a batch's Board commit, once for
//!   each of its repositories, and after a publish's base fetch (its `after`), which reads the
//!   file only when that base is the default branch (the work side knows the name, R31). The
//!   read names the blob the engine last read, so an unchanged blob reads no content.
//! - **What it found** ([`file_read`], [`WorkOutcome::FlowFileRead`]): a blob the engine read
//!   before (accepted, kept, offered or not readable) asks nothing; a missing file is "no
//!   file", but while a file is accepted it is a newer version with no content (`flow_file::NO_FILE`,
//!   Ruling R34); a fetch or read that failed writes one line on the repository's first Item,
//!   once in its batch (Ruling R35), and the accepted file stays; a file that does not parse (or
//!   breaks a rule of the flows over the layers below it, `flow::refusals`) writes its line
//!   number on each Item and the flows stay; else the card `flowfile-<owner>--<name>` asks, with
//!   what the file changes and each command and text it brings, both against the accepted file
//!   (none: the built-in flows), never against the SET HERE layer, so a Reset there runs nothing
//!   unseen. A file flow that names another kind than the layer that fixes its id (My defaults,
//!   the file accepted before, the repository's own layer) is left out and named (`leftOut`,
//!   Rulings R32 and R36).
//! - **The answer** ([`take_file_answer`]): `Use it` (the first file) or `Accept` (a newer one)
//!   stores the offered version as the REPO FILE layer (`flow::layers_of`; a removed file's drops
//!   it); `Not now` or `Keep my version` keeps the flows, and only a newer blob asks again. A remote device may not
//!   accept (`protocol::gate`). The card takes no clarify (Ruling R10 of P4). The offer is
//!   judged again at the Yes (Ruling R37, [`asked_again`]): when the flows changed since the
//!   card was asked, so that it would leave another flow out, the Yes is taken `superseded`,
//!   nothing is accepted, and the card is asked again with a new `askedAt`, as a Yes to a card
//!   asked at another time is.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Patch, Taking, Work, noted, taken};
use crate::domain::HudState;
use crate::domain::answers::SUPERSEDED;
use crate::domain::flow::{self, FileState, RepoFileView};
use crate::domain::flow_file::{self, FileContent, FileRecord, FileVersion};
use crate::domain::ids::{InboxId, QuestionId, RepoName, Timestamp};
use crate::domain::inbox::InboxDoc;
use crate::domain::question::Question;

/// The first file's Yes.
pub const USE_IT: &str = "Use it";

/// The first file's No.
pub const NOT_NOW: &str = "Not now";

/// A newer file's Yes.
pub const ACCEPT: &str = "Accept";

/// A newer file's No.
pub const KEEP_MY_VERSION: &str = "Keep my version";

/// The prefix of the card's id (the gate reads it: a remote device may not accept).
pub const CARD_PREFIX: &str = "flowfile-";

/// The note of an answer the card does not take.
pub const ANSWER_THE_CARD: &str =
    "the flow file card takes Use it or Not now, or Accept or Keep my version";

/// What a read of the flow file found (`work::flow_file::read`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FileRead {
    /// The file's blob is the one the engine named as known: no content was read.
    Unchanged,
    /// `origin/<default branch>` holds no `.jarvis/flows.json`.
    Missing,
    /// The file: its blob and its text.
    Found {
        /// The git blob.
        blob: String,
        /// The text.
        text: String,
    },
    /// The fetch or the read failed: git's reason.
    Failed(String),
    /// A publish fetched another base than the default branch: nothing was read.
    NotRead,
}

/// The card's id for `repo`: `flowfile-<owner>--<name>`, one per repository, asked again under it.
#[must_use]
pub fn card_id(repo: &RepoName) -> QuestionId {
    QuestionId::of_flow_file(repo)
}

/// Whether `asked` is a flow file card.
#[must_use]
pub(crate) fn is_file_card(asked: &Question) -> bool {
    matches!(asked, Question::FlowFile { .. })
}

/// Whether `answer` to the Question `question` accepts a flow file: what a remote device may
/// not send (P4 Task 11).
#[must_use]
pub fn accepts_remotely(question: &QuestionId, answer: &str) -> bool {
    let said = answer.trim();
    question.as_str().starts_with(CARD_PREFIX)
        && (said.eq_ignore_ascii_case(USE_IT) || said.eq_ignore_ascii_case(ACCEPT))
}

/// The read of `repo`'s flow file, naming the blob the engine read last; `after` is the base a
/// publish fetched just before (none: the read fetches the default branch itself).
#[must_use]
pub(crate) fn read_work(state: &HudState, repo: &RepoName, after: Option<String>) -> Work {
    Work::ReadFlowFile {
        repo: repo.clone(),
        known: state
            .flow_files
            .get(repo)
            .and_then(|record| record.view.as_ref())
            .map(|view| view.blob.clone()),
        after,
    }
}

/// The line on each Item of the repository when the file was not read.
#[must_use]
pub fn not_read_line(reason: &str) -> String {
    format!("{}: {reason}; the accepted file stays", not_read_lead())
}

/// What leads [`not_read_line`].
fn not_read_lead() -> String {
    format!("the flow file {} was not read", flow_file::PATH)
}

/// The line on each Item of the repository when the file does not read.
#[must_use]
pub fn unreadable_line(line: u32, why: &str) -> String {
    format!(
        "the flow file {} does not read: line {line}: {why}; the flows stay as they are",
        flow_file::PATH
    )
}

/// The content of `version`, as the diff reads it; empty for none (the built-in flows).
fn content_of(version: Option<&FileVersion>) -> FileContent {
    version.map_or_else(FileContent::default, |version| {
        FileContent::from_layer(&version.layer)
    })
}

/// What `read` of `repo`'s flow file commits at `now` (see the module's head); none when it
/// commits nothing.
#[must_use]
pub(crate) fn file_read(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
    read: &FileRead,
    now: &Timestamp,
) -> Option<Patch> {
    let record = state.flow_files.get(repo);
    let accepted_now = record.and_then(|record| record.accepted.as_ref());
    let (blob, text) = match read {
        FileRead::Failed(reason) => return not_read(state, repo, reason, now),
        // Ruling R34: no file while one is accepted is a newer version with no content.
        FileRead::Missing if accepted_now.is_some() => (flow_file::NO_FILE, None),
        FileRead::Unchanged | FileRead::NotRead | FileRead::Missing => return None,
        FileRead::Found { blob, text } => (blob.as_str(), Some(text)),
    };
    let known = record.is_some_and(|record| {
        record.view.as_ref().is_some_and(|view| view.blob == blob)
            || record
                .accepted
                .as_ref()
                .is_some_and(|accepted| accepted.blob == blob)
    });
    if known {
        return None;
    }
    let mut next = state.clone();
    let card = card_id(repo);
    next.questions.remove(&card);
    let checked = match text {
        Some(text) => checked(state, inbox, repo, text),
        None => Ok((FileContent::default(), Vec::new())),
    };
    let entry = next
        .flow_files
        .entry(repo.clone())
        .or_insert_with(|| FileRecord {
            view: None,
            accepted: None,
            offered: None,
        });
    let view = |state: FileState| {
        Some(RepoFileView {
            blob: blob.to_owned(),
            state,
            read_at: now.clone(),
        })
    };
    let (content, left_out) = match checked {
        Ok(read) => read,
        Err(error) => {
            entry.view = view(FileState::Invalid {
                line: error.line,
                why: error.why.clone(),
            });
            entry.offered = None;
            lines_on(
                &mut next,
                repo,
                &unreadable_line(error.line, &error.why),
                now,
            );
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        }
    };
    entry.view = view(FileState::Offered);
    let question = asks(repo, blob, entry.accepted.as_ref(), &content, left_out, now);
    entry.offered = Some(FileVersion {
        blob: blob.to_owned(),
        layer: content.layer(),
    });
    next.questions.insert(card.clone(), question);
    Some(Patch {
        state: Some(next),
        asked: vec![card],
        ..Patch::default()
    })
}

/// The card that offers `content` (the file's blob `blob`, less the flows `left_out`) of `repo`
/// at `now`: what it changes and each command it brings, against the version `accepted`.
fn asks(
    repo: &RepoName,
    blob: &str,
    accepted: Option<&FileVersion>,
    content: &FileContent,
    left_out: Vec<String>,
    now: &Timestamp,
) -> Question {
    let from = content_of(accepted);
    Question::FlowFile {
        item: None,
        repo: repo.as_str().to_owned(),
        blob: blob.to_owned(),
        changes: flow_file::diff(&from, content),
        new_commands: flow_file::new_commands(&from, content),
        left_out,
        first: accepted.is_none(),
        asked_at: now.clone(),
    }
}

/// The offer of `repo`'s open card `asked`, judged again at its Yes (Ruling R37): the flows
/// may have changed since the card was asked, and the user approves only what a card showed.
/// The card to ask again at `now` and the version it offers, when a flow of the offer now
/// names another kind than the layer that fixes its id (`flow_file::leave_out_other_kinds`, as
/// at the read), so the card's `leftOut` or `changes` would differ; none when the card asked
/// is still what the Yes takes.
fn asked_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
    asked: &Question,
    now: &Timestamp,
) -> Option<(Question, FileVersion)> {
    let Question::FlowFile {
        left_out, asked_at, ..
    } = asked
    else {
        return None;
    };
    let record = state.flow_files.get(repo)?;
    let offered = record.offered.as_ref()?;
    let mut content = FileContent::from_layer(&offered.layer);
    let mut left_out = left_out.clone();
    left_out.extend(flow_file::leave_out_other_kinds(
        &mut content,
        &flow::layers_of_repo(state, inbox, repo),
    ));
    left_out.extend(flow_file::leave_out_review_writes(&mut content));
    let accepted = record.accepted.as_ref();
    let same = asks(
        repo,
        &offered.blob,
        accepted,
        &content,
        left_out.clone(),
        asked_at,
    );
    if same == *asked {
        return None;
    }
    let version = FileVersion {
        blob: offered.blob.clone(),
        layer: content.layer(),
    };
    let again = asks(repo, &offered.blob, accepted, &content, left_out, now);
    Some((again, version))
}

/// The content of the file `text` of `repo` the card offers, and each flow it leaves out
/// (Rulings R32 and R36: a flow that names another kind than the layer that fixes its id, My
/// defaults, the file accepted before or the repository's own layer; a label rule of the file
/// that names it goes with it).
///
/// # Errors
/// The [`flow_file::FileError`] of a text that does not read, or whose content breaks a rule
/// of the flows over My defaults (line 1, every reason).
fn checked(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
    text: &str,
) -> Result<(FileContent, Vec<String>), flow_file::FileError> {
    let mut content = flow_file::parse(text)?;
    let now = flow::layers_of_repo(state, inbox, repo);
    let mut left_out = flow_file::leave_out_other_kinds(&mut content, &now);
    left_out.extend(flow_file::leave_out_review_writes(&mut content));
    let below = flow::layers_below(state, inbox, None);
    let reasons = flow::refusals(&content.layer(), &below);
    if reasons.is_empty() {
        Ok((content, left_out))
    } else {
        Err(flow_file::FileError {
            line: 1,
            why: reasons.join("; "),
        })
    }
}

/// The card's line of a file flow left out (Ruling R32).
#[must_use]
pub fn another_kind(file_name: &str, local_name: &str) -> String {
    format!("{file_name} in the file has the id of your flow {local_name}, with another kind")
}

/// What a read that failed for `reason` commits (Ruling R35): one line on the first live Item
/// of `repo` in an open batch or the loose group (not done or skipped), once in that Item's batch (or loose group) since it began, whatever the words; the
/// accepted file stays.
fn not_read(state: &HudState, repo: &RepoName, reason: &str, now: &Timestamp) -> Option<Patch> {
    let (id, item) = state.items.iter().find(|(_, item)| {
        item.repo == repo.as_str()
            && !matches!(
                item.class,
                crate::domain::Class::Done | crate::domain::Class::Skipped
            )
            && crate::domain::batch_view::focus_of_item(state, item).is_some()
    })?;
    let since = match &item.batch {
        Some(batch) => state
            .workspace
            .batches
            .get(batch)
            .map(|batch| batch.began_at),
        None => state.workspace.loose_began_at,
    };
    let lead = not_read_lead();
    if item.lines_since(since).any(|line| line.starts_with(&lead)) {
        return None;
    }
    let mut next = state.clone();
    next.items.get_mut(id)?.add_line(now, not_read_line(reason));
    Some(Patch {
        state: Some(next),
        ..Patch::default()
    })
}

/// Writes `line` once on each Item of `repo`.
fn lines_on(state: &mut HudState, repo: &RepoName, line: &str, now: &Timestamp) {
    for item in state
        .items
        .values_mut()
        .filter(|item| item.repo == repo.as_str())
    {
        item.add_line(now, line.to_owned());
    }
}

/// What the answer `doc` (`id`) to the flow file card `question` (`asked`) commits at `now` (see
/// the module's head).
#[must_use]
pub(crate) fn take_file_answer(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    now: &Timestamp,
) -> Taking {
    let (
        InboxDoc::Answer {
            answer, clarify, ..
        },
        Question::FlowFile { repo, blob, .. },
    ) = (doc, asked)
    else {
        return noted(id, doc, now, None);
    };
    let Ok(repo) = RepoName::new(repo.as_str()) else {
        return noted(id, doc, now, Some(SUPERSEDED));
    };
    let offered = state
        .flow_files
        .get(&repo)
        .and_then(|record| record.offered.as_ref())
        .is_some_and(|offered| offered.blob == *blob);
    if !offered {
        return noted(id, doc, now, Some(SUPERSEDED));
    }
    let said = answer.trim();
    let yes = said.eq_ignore_ascii_case(USE_IT) || said.eq_ignore_ascii_case(ACCEPT);
    let no = said.eq_ignore_ascii_case(NOT_NOW) || said.eq_ignore_ascii_case(KEEP_MY_VERSION);
    if *clarify || !(yes || no) {
        return noted(id, doc, now, Some(ANSWER_THE_CARD));
    }
    let mut next = state.clone();
    // Ruling R37: a Yes to an offer the flows changed under is not a Yes to this card.
    if yes && let Some((again, version)) = asked_again(state, inbox, &repo, asked, now) {
        next.questions.insert(question.clone(), again);
        if let Some(record) = next.flow_files.get_mut(&repo) {
            record.offered = Some(version);
        }
        return Taking::Taken(Patch {
            state: Some(next),
            inbox: taken(id, doc, now, Some(SUPERSEDED.to_owned())),
            asked: vec![question.clone()],
            ..Patch::default()
        });
    }
    next.questions.remove(question);
    if let Some(record) = next.flow_files.get_mut(&repo) {
        let offered = record.offered.take();
        let state = if yes {
            // Ruling R34: Accept of a removed file drops the REPO FILE layer.
            record.accepted = offered.filter(|version| version.blob != flow_file::NO_FILE);
            FileState::Accepted
        } else {
            FileState::KeptMine
        };
        if let Some(view) = record.view.as_mut() {
            view.state = state;
        }
        if yes && record.accepted.is_none() {
            record.view = None;
        }
    }
    Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, now, None),
        ..Patch::default()
    })
}
