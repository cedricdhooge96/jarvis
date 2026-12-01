//! The per-repository conditions of a Worker's start (spec §9.1, D4, the worker prompt's
//! `{reviewers}`): a clone `claude --bg` does not trust yet, and who reviews.
//!
//! No card is asked for either any more. The engine writes the trust entry of an untrusted
//! clone at the first start in its repository, once per repository and Run: the board step's
//! [`RepoFacts`] put the repository in `run.trusting` (its starts wait, so no `--bg` races the
//! write), and the write ([`Work::Trust`]) goes out with the commit whose dispatch first holds
//! one of its starts for it (`dispatch::trust_writes`, final review 1): a gate answered No, a
//! repository whose Items are left out, held or past Max starts writes nothing. The entry
//! written is one line on the Item whose start waited, `trusted <clone> for Workers`.
//! A write that fails, or a `--bg` that still meets "Workspace not trusted" after it, asks the
//! trust `confirm` as before ([`trust_question`]), so neither re-ask path loops. Under the
//! write guard no entry is written: one "would trust" line, as for a Yes. Reviewers come from
//! the repository's Setup (`repo_setup::Reviewers`, its default CODEOWNERS minus the user,
//! else none).
//!
//! A repository Question is no single batch's: its answer is decided on the workspace whole
//! (Ruling R17, `rules::views`, [`repo_answer`] for an [`Asker`]): superseded only when asked
//! before the oldest open batch or loose group began, waiting only while none of them has its
//! Board commit.
//!
//! Old stores: an open trust `confirm` or reviewer `choice` still holds its repository's
//! starts, takes its answer ([`take_repo_answer`]), and a taken reviewer answer is still read
//! into `{reviewers}` ([`reviewer_answer`]). A repository Question has no Item: its `repo`
//! names the repository, and its id is `repo-<owner>-<name>-<k>` (the repository written as
//! its Items' ids write it).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::HudState;
use super::answers::{
    ANSWER_YES_OR_NO, NO_BATCH_IS_OPEN, SUPERSEDED, answered_before, answers, asked_again,
    asked_before_the_batch,
};
use super::asked::ask;
use super::dispatch::{WRITES_THE_TRUST, holds_a_start_for_trust};
use super::guard;
use super::hold::answered;
use super::host::HostName;
use super::ids::{InboxId, ItemId, QuestionId, RepoName, Timestamp};
use super::inbox::InboxDoc;
use super::item::{Class, Item};
use super::question::{Question, YES, YesNo};
use super::rules::{BoardCommit, Patch, Taking, Work, WorkContext, noted, taken};
use super::start_card;

/// The `next` of a repository's Todo Item once its trust `confirm` was answered No: for this
/// Run only (a new Run asks again).
const CLONE_NOT_TRUSTED: &str = "clone not trusted";

/// The note of a free-text reviewer answer that is no option and no GitHub login.
const NOT_A_LOGIN: &str = "not a GitHub login";

/// The start of the history line of a trust entry the helper could not write.
const NOT_WRITTEN: &str = "trust entry not written: ";

/// The start of [`trusted_line`].
const TRUSTED: &str = "trusted ";

/// What the trust `confirm`'s question holds before and after its clone.
const TRUST_ASK: (&str, &str) = ("Trust ", " for Workers?");

/// The trust `confirm`'s evidence starts with it; [`is_trust`] knows the Question by it.
const TRUST_LEAD: &str = "Claude Code refuses a `--bg` session in a folder you have not trusted.";

/// The reviewer `choice`'s question starts with it (an old store's card, spec §9.1 asks none);
/// [`is_reviewer`] knows the Question by it.
const REVIEWER_LEAD: &str = "Who reviews ";

/// What the board step read of one repository with a Todo Item, once per Run: whether its
/// clone is trusted on its host, and its CODEOWNERS entries (the fill's `{reviewers}`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoFacts {
    /// The repository.
    pub repo: RepoName,
    /// The host of its clone.
    pub host: HostName,
    /// Its clone on that host, as the host's scan found it.
    pub clone: PathBuf,
    /// Whether the host's `.claude.json` trusts the clone.
    pub trust: CloneTrust,
    /// The logins and teams of `.github/CODEOWNERS` at `origin/HEAD` ([`codeowners_of`]);
    /// none when the file could not be read.
    pub codeowners: Vec<String>,
    /// The user's GitHub login ("me"), never a reviewer.
    pub me: String,
}

/// What the board step found of a clone's trust on its host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloneTrust {
    /// The host's `.claude.json` trusts it.
    Trusted,
    /// It does not, or the read failed (a host down, a refused call): the engine writes the
    /// key.
    Untrusted,
    /// The host cannot work the repository's Items (no `claude` or no home folder): its
    /// ratings fail, so no Worker can start there and no trust is written (it would fail).
    HostUnfit,
}

/// The logins and teams a CODEOWNERS file names, each once, in the order it names them: per
/// line, the `@`-entries after the pattern, without their `@`. A blank line, a comment line
/// and a comment after an entry (`#` at the start of a word) are skipped, and so is an email
/// and any entry that is no reviewer ([`is_reviewer_name`]), so the options obey the rule a
/// free-text answer does.
#[must_use]
pub(crate) fn codeowners_of(text: &str) -> Vec<String> {
    let mut owners: Vec<String> = Vec::new();
    for line in text.lines() {
        let words = line
            .split_whitespace()
            .take_while(|word| !word.starts_with('#'));
        for word in words.skip(1) {
            let Some(owner) = word
                .strip_prefix('@')
                .filter(|owner| is_reviewer_name(owner))
            else {
                continue;
            };
            if !owners.iter().any(|known| known == owner) {
                owners.push(owner.to_owned());
            }
        }
    }
    owners
}

/// Whether `text` names a reviewer: a GitHub login, or a team as `org/team`, each part
/// `[A-Za-z0-9-]+` (`^[A-Za-z0-9-]+(/[A-Za-z0-9-]+)?$`). The one rule for the CODEOWNERS
/// entries and a free-text reviewer answer.
#[must_use]
fn is_reviewer_name(text: &str) -> bool {
    let mut parts = text.splitn(2, '/');
    parts.next().is_some_and(is_login) && parts.next().is_none_or(is_login)
}

/// Whether `text` reads as a GitHub login: `^[A-Za-z0-9-]+$`.
fn is_login(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// The words around the machine in a trust `confirm`'s evidence ([`host_of`] reads it back).
const TRUST_ON_HOST: (&str, &str) = (
    " Yes writes the trust entry on host ",
    ", as the trust prompt would.",
);

/// The trust `confirm` of `repo`'s clone at `clone` on `host`, asked at `now`.
#[must_use]
pub(crate) fn trust_question(
    repo: &RepoName,
    host: &HostName,
    clone: &Path,
    now: &Timestamp,
) -> Question {
    Question::Confirm {
        item: None,
        repo: Some(repo.as_str().to_owned()),
        question: format!("{}{}{}", TRUST_ASK.0, clone.display(), TRUST_ASK.1),
        recommended: Some(YES.to_owned()),
        evidence: format!("{TRUST_LEAD}{}{host}{}", TRUST_ON_HOST.0, TRUST_ON_HOST.1),
        options: YesNo::options(),
        draft: None,
        items: None,
        window: None,
        asked_at: now.clone(),
    }
}

/// The reviewer `choice` of `repo` as an old store holds it (spec §9.1 asks none any more),
/// with `options`, the first one recommended, asked at `now`: for tests of the old cards.
#[cfg(test)]
#[must_use]
pub(crate) fn reviewer_question(
    repo: &RepoName,
    options: Vec<String>,
    now: &Timestamp,
) -> Question {
    Question::Choice {
        item: None,
        repo: Some(repo.as_str().to_owned()),
        question: format!("{REVIEWER_LEAD}{repo}?"),
        recommended: options.first().cloned(),
        evidence: "The Worker asks this login to review its PR.".to_owned(),
        options,
        notes: None,
        draft: None,
        merge: None,
        clean_up: None,
        setup: None,
        round: None,
        asked_at: now.clone(),
    }
}

/// Whether `question` is a trust `confirm` ([`trust_question`]).
#[must_use]
pub(crate) fn is_trust(question: &Question) -> bool {
    matches!(question, Question::Confirm { item: None, evidence, .. } if evidence.starts_with(TRUST_LEAD))
}

/// Whether `question` is a reviewer `choice` an old store asked (`Who reviews <repo>?`).
#[must_use]
pub(crate) fn is_reviewer(question: &Question) -> bool {
    matches!(question, Question::Choice { item: None, question, .. } if question.starts_with(REVIEWER_LEAD))
}

/// The prefix of `repo`'s Question ids: `repo-<owner>-<name>`.
fn prefix_of(repo: &RepoName) -> String {
    format!("repo-{}", repo.as_str().replace('/', "-"))
}

/// The text of the answer Jarvis took for the Question `id` as it was asked, with no note (an
/// answer noted "answer Yes or No" or "not a GitHub login" leaves it open); a clarify is none.
#[must_use]
pub(crate) fn taken_answer<'a>(
    id: &QuestionId,
    question: &Question,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
) -> Option<&'a str> {
    taken_answer_doc(id, question, inbox).and_then(|(_, doc)| match doc {
        InboxDoc::Answer { answer, .. } => Some(answer.as_str()),
        _ => None,
    })
}

/// The `answer` doc [`taken_answer`] reads, with its inbox id (the worker prompt's fill
/// stages its attachments under that id).
#[must_use]
pub(crate) fn taken_answer_doc<'a>(
    id: &QuestionId,
    question: &Question,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
) -> Option<(&'a InboxId, &'a InboxDoc)> {
    inbox.iter().find(|(_, doc)| {
        matches!(
            doc,
            InboxDoc::Answer {
                clarify: false,
                done_at: Some(_),
                note: None,
                ..
            }
        ) && answers(doc, id, question)
    })
}

/// The reviewer this Run's reviewer `choice` of `repo` was answered with (taken trimmed, with
/// no note); none while it is open or when this Run asked none.
#[must_use]
pub(crate) fn reviewer_answer<'a>(
    state: &'a HudState,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
) -> Option<&'a str> {
    this_runs(state, is_reviewer)
        .filter(|(_, question)| question.repo() == Some(repo.as_str()))
        .find_map(|(id, question)| taken_answer(id, question, inbox))
}

/// The Questions of `repo` that `is_kind` names and this Run asked, with their ids.
fn asked_of<'a>(
    state: &'a HudState,
    repo: &RepoName,
    is_kind: fn(&Question) -> bool,
) -> Vec<(&'a QuestionId, &'a Question)> {
    state
        .questions
        .iter()
        .filter(|(_, question)| is_kind(question) && question.repo() == Some(repo.as_str()))
        .filter(|(_, question)| !asked_before_the_batch(state, question))
        .collect()
}

/// The repository Questions of `is_kind` this Run asked (not one the Run before asked, still
/// in a booting Run's state), with their ids.
fn this_runs(
    state: &HudState,
    is_kind: fn(&Question) -> bool,
) -> impl Iterator<Item = (&QuestionId, &Question)> {
    state
        .questions
        .iter()
        .filter(move |(_, question)| is_kind(question) && !asked_before_the_batch(state, question))
}

/// The repositories whose trust `confirm` this Run was answered No (D4): derived from the
/// Questions and their answers, as `park::parked` is, never from an Item's `next`.
#[must_use]
fn trust_refused(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> BTreeSet<String> {
    this_runs(state, is_trust)
        .filter(|(id, question)| {
            taken_answer(id, question, inbox)
                .is_some_and(|answer| YesNo::read(answer) == Some(YesNo::No))
        })
        .filter_map(|(_, question)| question.repo().map(str::to_owned))
        .collect()
}

/// The repositories whose Items start no Worker yet this Run (plan review I4): one whose
/// trust entry is being written (`run.trusting`, spec §9.1); one asked to trust its clone this
/// Run until the Run knows the clone is trusted (`run.trusted`: the entry written after the
/// Yes, [`trusted`]), so no `--bg` races the write; and one whose reviewer `choice` (an old
/// store's) has no answer taken (a clarify aside; an answer noted "answer Yes or No" or "not
/// a GitHub login" closed its Question, which was asked again).
#[must_use]
pub(crate) fn waits_on_repo(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> BTreeSet<String> {
    let run = &state.workspace;
    let known = &run.trusted;
    let mut repos = run.trusting.clone();
    for (_, question) in this_runs(state, is_trust) {
        if let Some(repo) = question.repo().filter(|repo| !known.contains(*repo)) {
            repos.insert(repo.to_owned());
        }
    }
    for (id, question) in this_runs(state, is_reviewer) {
        if !answered(id, question, inbox)
            && let Some(repo) = question.repo()
        {
            repos.insert(repo.to_owned());
        }
    }
    repos
}

/// Makes every `todo` Item of a repository whose trust `confirm` this Run was answered No
/// ([`trust_refused`]) `blocked` with [`CLONE_NOT_TRUSTED`]: one the board read again and one
/// that is new (a poll's change, a request) alike. The Items it blocked.
pub(super) fn block_untrusted(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Vec<ItemId> {
    let refused = trust_refused(state, inbox);
    let mut blocked = Vec::new();
    for (id, item) in &mut state.items {
        if item.class == Class::Todo && refused.contains(item.repo.as_str()) {
            item.class = Class::Blocked;
            item.next = Some(CLONE_NOT_TRUSTED.to_owned());
            blocked.push(id.clone());
        }
    }
    blocked
}

/// What the board step's `facts` of one repository commit (spec §9.1: no card). A clone the
/// host trusts puts its repository in `run.trusted`. An untrusted clone
/// ([`CloneTrust::Untrusted`]; never on a host that cannot work the Items,
/// [`CloneTrust::HostUnfit`]), when this Run holds no trust `confirm` of the repository that
/// is open or was answered No:
///
/// - under the write guard, today's "would trust" line ([`trust_held`]) and the repository
///   counted trusted, unless it already is;
/// - while it waits for its write (`run.trusting`): past the gate's Yes, with a start held for
///   it (`dispatch::holds_a_start_for_trust`), the same [`Work::Trust`] again, nothing else (a
///   restart lost the first, and the queue drops one still running); else nothing;
/// - once this Run knew the clone trusted (`run.trusted`), the trust `confirm` (one automatic
///   write per repository and Run);
/// - else the repository in `run.trusting`, and no write: spec §9.1 writes the entry at the
///   first start in the repository (Ruling T6, final review 1), which the dispatch's commit
///   sends (`dispatch::trust_writes`).
///
/// The Items' `next` stays as it is: the gate decides what waits. `None` when nothing changes.
pub(super) fn repo_read(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    facts: &RepoFacts,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let run = &state.workspace;
    let repo = facts.repo.as_str();
    match facts.trust {
        CloneTrust::HostUnfit => None,
        CloneTrust::Trusted => {
            if run.trusted.contains(repo) && !run.trusting.contains(repo) {
                return None;
            }
            let mut next = state.clone();
            let run = &mut next.workspace;
            run.trusted.insert(repo.to_owned());
            run.trusting.remove(repo);
            Some(Patch {
                state: Some(next),
                ..Patch::default()
            })
        }
        CloneTrust::Untrusted => {
            let card_holds =
                asked_of(state, &facts.repo, is_trust)
                    .into_iter()
                    .any(|(id, question)| {
                        taken_answer(id, question, inbox)
                            .is_none_or(|answer| YesNo::read(answer) == Some(YesNo::No))
                    });
            if card_holds {
                return None;
            }
            if ctx.write_guard {
                // Final review M4: under the guard no entry is written, and the Run counts the
                // clone trusted, since no Worker starts; the same facts at a resume do nothing.
                if run.trusted.contains(repo) {
                    return None;
                }
                let clone = facts.clone.display().to_string();
                return Some(Patch {
                    state: Some(trust_held(state, &facts.repo, Some(&clone), now)),
                    ..Patch::default()
                });
            }
            // Spec §9.1, Ruling T6, final review 1: the entry is a grant, written at the first
            // start in the repository; a restart lost a write a held start waits for.
            if run.trusting.contains(repo) {
                let waits =
                    start_card::passed(state, inbox) && holds_a_start_for_trust(state, repo);
                return waits.then(|| Patch {
                    work: vec![Work::Trust {
                        repo: facts.repo.clone(),
                        host: None,
                    }],
                    ..Patch::default()
                });
            }
            let mut next = state.clone();
            if run.trusted.contains(repo) {
                let question = trust_question(&facts.repo, &facts.host, &facts.clone, now);
                let asked = ask(
                    &mut next,
                    &state.questions,
                    inbox,
                    &prefix_of(&facts.repo),
                    question,
                );
                next.workspace.trusted.remove(repo);
                return Some(Patch {
                    state: Some(next),
                    asked: asked.into_iter().collect(),
                    ..Patch::default()
                });
            }
            next.workspace.trusting.insert(repo.to_owned());
            Some(Patch {
                state: Some(next),
                ..Patch::default()
            })
        }
    }
}

/// The line of a trust entry the engine wrote for `clone`: "trusted <clone> for Workers".
#[must_use]
pub(crate) fn trusted_line(clone: &Path) -> String {
    format!("{TRUSTED}{} for Workers", clone.display())
}

/// What the helper's trust write for `repo` commits (the automatic one, or a `confirm`'s
/// Yes): the repository leaves `run.trusting`; once written, it is in `run.trusted` (its Items
/// may start, with their claims, and `rules::released_reads` reads its followed PRs after
/// the commit, Ruling 3C-P14), with [`trusted_line`] on the Item whose start waited for it
/// (else its first `todo` Item; final review 1); else the trust `confirm` under a new id (when `place`, the host
/// and clone the write tried, is known: the automatic write is not tried twice), and the line
/// "trust entry not written: <reason>" on each of the repository's Todo Items.
pub(super) fn trusted(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
    place: Option<&(HostName, PathBuf)>,
    written: &Result<(), String>,
    now: &Timestamp,
) -> Option<Patch> {
    let mut next = state.clone();
    let Err(reason) = written else {
        // Written: the repository's Items may start (`waits_on_repo`).
        let run = &mut next.workspace;
        let was_writing = run.trusting.remove(repo.as_str());
        if !run.trusted.insert(repo.as_str().to_owned()) && !was_writing {
            return None;
        }
        let waited = |item: &&mut Item| {
            item.repo == repo.as_str() && item.next.as_deref() == Some(WRITES_THE_TRUST)
        };
        let todo = |item: &&mut Item| item.repo == repo.as_str() && item.class == Class::Todo;
        let first = next.items.values_mut().find(waited);
        let first = match first {
            Some(item) => Some(item),
            None => next.items.values_mut().find(todo),
        };
        if let (Some(item), Some((_, clone))) = (first, place) {
            item.add_line(now, trusted_line(clone));
        }
        return Some(Patch {
            state: Some(next),
            ..Patch::default()
        });
    };
    let mut asked = Vec::new();
    next.workspace.trusting.remove(repo.as_str());
    for item in next
        .items
        .values_mut()
        .filter(|item| item.repo == repo.as_str() && item.class == Class::Todo)
    {
        item.add_line(now, format!("{NOT_WRITTEN}{reason}"));
    }
    if let Some((host, clone)) = place {
        let question = trust_question(repo, host, clone, now);
        asked.extend(ask(
            &mut next,
            &state.questions,
            inbox,
            &prefix_of(repo),
            question,
        ));
    }
    Some(Patch {
        state: Some(next),
        asked,
        ..Patch::default()
    })
}

/// What a `--bg` refused with "Workspace not trusted" does to `repo` in `next` (a Worker's
/// start, Task 11), also after the automatic write (spec §9.1: one per repository and Run):
/// the Run no longer knows the clone trusted (`run.trusted` and `run.trusting` lose it), and
/// its trust `confirm` is asked on `host` and `clone`, unless this Run holds an open or No'd
/// one. The new Question's id, when one was asked.
pub(super) fn trust_again(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
    host: &HostName,
    clone: &Path,
    now: &Timestamp,
) -> Option<QuestionId> {
    let open = asked_of(next, repo, is_trust)
        .into_iter()
        .any(|(id, question)| {
            taken_answer(id, question, inbox)
                .is_none_or(|answer| YesNo::read(answer) == Some(YesNo::No))
        });
    let questions = next.questions.clone();
    let run = &mut next.workspace;
    run.trusted.remove(repo.as_str());
    run.trusting.remove(repo.as_str());
    if open {
        return None;
    }
    let question = trust_question(repo, host, clone, now);
    ask(next, &questions, inbox, &prefix_of(repo), question)
}

/// `state` with the trust of `repo`'s `clone` held by the write guard (the board step's
/// automatic write, or an old store's `confirm` Yes): `repo` in `run.trusted`, and one
/// [`guard::would_trust`] line on its first `todo` Item (a repository holds one trust entry, so
/// one line, not one per Item). [`trust_held_on`] reads the line back at a resume.
fn trust_held(state: &HudState, repo: &RepoName, clone: Option<&str>, now: &Timestamp) -> HudState {
    let mut next = state.clone();
    let began_at = next.workspace.began_at();
    next.workspace.trusted.insert(repo.as_str().to_owned());
    let first = next
        .items
        .values_mut()
        .find(|item| item.repo == repo.as_str() && item.class == Class::Todo);
    if let (Some(item), Some(clone)) = (first, clone) {
        item.add_once(now, guard::would_trust(clone), began_at);
    }
    next
}

/// The machine a trust `confirm` names ([`trust_question`]'s evidence, "… on host <host>, …"):
/// its Yes writes the entry there (P3 Task 7). None for any other Question.
fn host_of(question: &Question) -> Option<HostName> {
    let Question::Confirm { evidence, .. } = question else {
        return None;
    };
    let (_, rest) = evidence.split_once(TRUST_ON_HOST.0)?;
    let (host, _) = rest.rsplit_once(TRUST_ON_HOST.1)?;
    HostName::new(host).ok()
}

/// The clone a trust `confirm` asks about, from its [`trust_question`] text.
fn clone_of(question: &Question) -> Option<&str> {
    let Question::Confirm { question, .. } = question else {
        return None;
    };
    question
        .strip_prefix(TRUST_ASK.0)?
        .strip_suffix(TRUST_ASK.1)
}

/// The repositories whose trust this Run's guard held (a [`guard::WOULD_TRUST`] line on one of
/// their Items since `run.beganAt`): a Run resumed without the guard does not know them trusted,
/// so its repository facts ask again and no `--bg` races the entry.
#[must_use]
pub(crate) fn trust_held_on(state: &HudState) -> BTreeSet<String> {
    let began_at = state.workspace.began_at();
    state
        .items
        .values()
        .filter(|item| {
            item.lines_since(began_at)
                .any(|line| line.starts_with(guard::WOULD_TRUST))
        })
        .map(|item| item.repo.as_str().to_owned())
        .collect()
}

/// What an answer to a repository Question (`asked`, id `question`) does (`answers::take_answer`
/// hands it over); the trust `confirm` after a failed automatic write or a refused `--bg`, and
/// either card found open in an old store:
///
/// - With no live Run: taken with [`NO_BATCH_IS_OPEN`]. Asked before the live Run began (the
///   Run before's, still in a booting Run's state), or answered already (another answer to it
///   was taken, a clarify aside): [`SUPERSEDED`]. While the live Run's Board commit is awaited
///   it waits, untaken (the hosts' clones are not known yet).
/// - A clarify: taken, nothing else.
/// - The trust `confirm`: Yes (free text that reads yes too, Ruling B-F5) is taken and the
///   Run's I/O writes the trust entry on the host ([`Work::Trust`]), under the write guard one
///   "would trust" line instead ([`trust_held`]); No makes the
///   repository's Todo Items `blocked` with [`CLONE_NOT_TRUSTED`] for this Run.
/// - The reviewer `choice`: an option, or a text that names a reviewer
///   ([`is_reviewer_name`]), is taken trimmed, with no note (the worker prompt's fill reads it
///   back by id and `askedAt`).
/// - An answer not accepted (a trust text that reads neither Yes nor No: [`ANSWER_YES_OR_NO`];
///   a reviewer that is no option and names no one: [`NOT_A_LOGIN`]) is taken with its note,
///   and the same Question is asked again under a new id, with `notify`: the HUD closes the
///   card of an answered Question, whatever its note, so the user answers the new one.
#[expect(
    clippy::too_many_arguments,
    reason = "take_answer's own arguments, and the Question it matched"
)]
pub(super) fn take_repo_answer(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    question: &QuestionId,
    asked: &Question,
    clarify: bool,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let who = Asker {
        open: state.workspace.live().is_some(),
        superseded: asked_before_the_batch(state, asked),
        board,
    };
    repo_answer(state, inbox, (id, doc), question, asked, clarify, ctx, who)
}

/// Who an answer to a repository Question is decided for (see [`take_repo_answer`]): one
/// batch's view, or the workspace whole (Ruling R17, `rules::views`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Asker {
    /// Whether any work is open: a live batch on a view; any open batch or loose Item on the
    /// workspace.
    pub(crate) open: bool,
    /// Whether the Question was asked before the work that asked it began: before the batch
    /// on a view; on the workspace, before the oldest open batch or loose group began.
    pub(crate) superseded: bool,
    /// Whether the hosts' clones are known: the batch's Board commit; on the workspace, the
    /// commit of any open batch or of the loose group.
    pub(crate) board: BoardCommit,
}

/// [`take_repo_answer`] for `who`.
#[expect(
    clippy::too_many_arguments,
    reason = "take_answer's own arguments, the Question it matched, and who decides it"
)]
pub(crate) fn repo_answer(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    clarify: bool,
    ctx: &WorkContext<'_>,
    who: Asker,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let only = |note: Option<&str>| Some(noted(id, doc, now, note));
    if !who.open {
        return only(Some(NO_BATCH_IS_OPEN));
    }
    if answered_before(inbox, id, question, asked) || who.superseded {
        return only(Some(SUPERSEDED));
    }
    if who.board == BoardCommit::Awaited {
        return None;
    }
    if clarify {
        return only(None);
    }
    let (Some(repo), InboxDoc::Answer { answer, .. }) =
        (asked.repo().and_then(|repo| RepoName::new(repo).ok()), doc)
    else {
        return only(Some(SUPERSEDED));
    };
    let ask_again =
        |note: &str| asked_again(state, inbox, (id, doc), &prefix_of(&repo), asked, note, now);
    if is_reviewer(asked) {
        let trimmed = answer.trim();
        let known = asked.options().iter().any(|option| option == trimmed);
        if !known && !is_reviewer_name(trimmed) {
            return ask_again(NOT_A_LOGIN);
        }
        let mut kept = doc.clone();
        if let InboxDoc::Answer { answer, .. } = &mut kept {
            trimmed.clone_into(answer);
        }
        return Some(Taking::Taken(Patch {
            inbox: taken(id, &kept, now, None),
            ..Patch::default()
        }));
    }
    if YesNo::read(answer) == Some(YesNo::Yes) {
        // Under the guard (final review M4) no `.claude.json` is written: one "would trust"
        // line, and the repository counts as trusted in this Run, since no Worker starts.
        let state = ctx
            .write_guard
            .then(|| trust_held(state, &repo, clone_of(asked), now));
        let work = if state.is_some() {
            Vec::new()
        } else {
            vec![Work::Trust {
                repo,
                host: host_of(asked),
            }]
        };
        return Some(Taking::Taken(Patch {
            state,
            inbox: taken(id, doc, now, None),
            work,
            ..Patch::default()
        }));
    }
    if YesNo::read(answer) != Some(YesNo::No) {
        return ask_again(ANSWER_YES_OR_NO);
    }
    let mut next = state.clone();
    for item in next
        .items
        .values_mut()
        .filter(|item| item.repo == repo.as_str() && item.class == Class::Todo)
    {
        item.class = Class::Blocked;
        item.next = Some(CLONE_NOT_TRUSTED.to_owned());
    }
    Some(Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, now, None),
        ..Patch::default()
    }))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use serde_json::json;

    use super::{
        CloneTrust, RepoFacts, codeowners_of, is_reviewer, is_trust, reviewer_question,
        trust_question, waits_on_repo,
    };
    use crate::domain::carry::examples::{item, state};
    use crate::domain::examples::at;

    use crate::domain::rules::{
        BoardCommit, Patch, Taking, WorkOutcome, WorkResult, apply, in_context, in_context_guarded,
        take,
    };
    use crate::domain::{
        Class, HostName, HudState, InboxDoc, InboxId, ItemId, Question, QuestionId, RepoName, Work,
    };

    const NOW: &str = "2026-11-01T12:00:00.000Z";
    const LATER: &str = "2026-11-01T12:05:00.000Z";
    const START: &str = "1793530000000-start-a1";
    const STARTED: &str = "2026-11-01T10:30:00.000Z";
    const CLONE: &str = "/home/reviewer-a/src/demo";

    fn repo() -> RepoName {
        RepoName::new("acme/demo").unwrap()
    }

    fn host() -> HostName {
        HostName::new("This machine").unwrap()
    }

    fn logins(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn facts(trusted: bool) -> RepoFacts {
        let trust = if trusted {
            CloneTrust::Trusted
        } else {
            CloneTrust::Untrusted
        };
        RepoFacts {
            repo: repo(),
            host: host(),
            clone: PathBuf::from(CLONE),
            trust,
            codeowners: logins(&["reviewer-a"]),
            me: "acme-demo".to_owned(),
        }
    }

    /// A Run waiting at its gate over acme/demo#7 (todo) and #8 (in review), begun at
    /// [`STARTED`], and its start doc.
    fn waiting() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
        let mut state = state(
            vec![
                ("acme-demo-7", item("acme/demo", 7, "todo")),
                ("acme-demo-8", item("acme/demo", 8, "in-review")),
            ],
            Vec::new(),
        );
        crate::domain::examples::put_batch(&mut state).began_at = u64::try_from(
            crate::domain::Timestamp::new(STARTED)
                .unwrap()
                .epoch_millis(),
        )
        .unwrap();
        let start: InboxDoc = serde_json::from_value(json!({
            "kind": "newBatch", "source": {"type": "iteration", "project": "acme/6"},
            "name": null, "agentsAtOnce": 2, "newItems": "ask",
            "at": STARTED, "doneAt": STARTED, "note": null
        }))
        .unwrap();
        (
            state,
            BTreeMap::from([(InboxId::new(START).unwrap(), start)]),
        )
    }

    /// [`waiting`] past its gate's Yes (`run-1`, asked at [`NOW`], its Yes taken).
    fn passed() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
        let (mut state, mut inbox) = waiting();
        let gate = Question::Confirm {
            item: None,
            repo: Some(String::new()),
            question: "Start the Workers for this plan?".to_owned(),
            recommended: None,
            evidence: crate::domain::start_card::GATE_EVIDENCE.to_owned(),
            options: logins(&["Yes", "No"]),
            draft: None,
            items: Some(vec![ItemId::new("acme-demo-7").unwrap()]),
            window: None,
            asked_at: at(NOW),
        };
        state
            .questions
            .insert(QuestionId::new("run-1").unwrap(), gate);
        let yes: InboxDoc = serde_json::from_value(json!({
            "kind": "answer", "question": "run-1", "questionAskedAt": NOW,
            "answer": "Yes", "attachments": [], "at": NOW, "doneAt": NOW, "note": null
        }))
        .unwrap();
        inbox.insert(InboxId::new("1793534400100-answer-g").unwrap(), yes);
        (state, inbox)
    }

    /// The reviewer `choice` an old store holds (spec §9.1 asks none any more), as it was asked.
    fn old_reviewer_card(now: &str) -> Question {
        reviewer_question(&repo(), logins(&["reviewer-a", "reviewer-b"]), &at(now))
    }

    /// [`waiting`] with the trust `confirm` (`repo-acme-demo-1`) and the reviewer `choice`
    /// (`repo-acme-demo-2`) an old store's Run asked, both open.
    fn with_old_cards() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
        let (mut state, inbox) = waiting();
        state.questions.insert(
            QuestionId::new("repo-acme-demo-1").unwrap(),
            trust_question(&repo(), &host(), Path::new(CLONE), &at(NOW)),
        );
        state.questions.insert(
            QuestionId::new("repo-acme-demo-2").unwrap(),
            old_reviewer_card(NOW),
        );
        state
            .workspace
            .question_ids
            .insert("repo-acme-demo".to_owned(), 2);
        (state, inbox)
    }

    fn read(
        state: &HudState,
        inbox: &BTreeMap<InboxId, InboxDoc>,
        facts: RepoFacts,
        now: &str,
    ) -> Option<Patch> {
        read_guarded(state, inbox, facts, now, false)
    }

    fn read_guarded(
        state: &HudState,
        inbox: &BTreeMap<InboxId, InboxDoc>,
        facts: RepoFacts,
        now: &str,
        guarded: bool,
    ) -> Option<Patch> {
        let result = WorkResult {
            batch: crate::domain::BatchId::new("run").unwrap(),
            outcome: WorkOutcome::RepoRead(facts),
        };
        in_context_guarded(&at(now), &[], guarded, |ctx| {
            apply(state, inbox, &result, ctx)
        })
    }

    /// The helper's trust write for acme/demo landed on `state`, `written`.
    fn wrote(
        state: &HudState,
        inbox: &BTreeMap<InboxId, InboxDoc>,
        written: Result<(), String>,
    ) -> Option<Patch> {
        let result = WorkResult {
            batch: crate::domain::BatchId::new("run").unwrap(),
            outcome: WorkOutcome::Trusted {
                repo: repo(),
                place: Some((host(), PathBuf::from(CLONE))),
                written,
            },
        };
        in_context(&at(LATER), &[], |ctx| apply(state, inbox, &result, ctx))
    }

    /// `state` with `patch`'s state, and the inbox with its docs.
    fn landed(
        state: &HudState,
        inbox: &mut BTreeMap<InboxId, InboxDoc>,
        patch: Option<Patch>,
    ) -> HudState {
        let Some(patch) = patch else {
            return state.clone();
        };
        inbox.extend(patch.inbox);
        patch.state.unwrap_or_else(|| state.clone())
    }

    /// The answer `answer` to Question `question` of `state`, taken at [`LATER`].
    fn answer(
        state: &HudState,
        inbox: &mut BTreeMap<InboxId, InboxDoc>,
        question: &str,
        answer: &str,
    ) -> Option<Taking> {
        let asked_at = state.questions[&QuestionId::new(question).unwrap()].asked_at();
        let id = InboxId::new(format!("1793534700000-answer-{question}-{}", inbox.len())).unwrap();
        let doc: InboxDoc = serde_json::from_value(json!({
            "kind": "answer", "question": question, "questionAskedAt": asked_at,
            "answer": answer, "attachments": [], "at": LATER, "doneAt": null, "note": null
        }))
        .unwrap();
        let taking = in_context(&at(LATER), &[], |ctx| {
            take(state, inbox, &id, &doc, ctx, BoardCommit::Landed)
        });
        if let Some(Taking::Taken(patch)) = &taking {
            inbox.extend(patch.inbox.clone());
        }
        taking
    }

    fn trust_write() -> Vec<Work> {
        vec![Work::Trust {
            repo: repo(),
            host: None,
        }]
    }

    fn lines(state: &HudState, item: &str) -> Vec<String> {
        state.items[&ItemId::new(item).unwrap()]
            .history
            .values()
            .cloned()
            .collect()
    }

    #[test]
    fn codeowners_lists_the_entries_once_in_order_without_comments() {
        let text = "# Who owns what\n\n* @reviewer-a @acme/core\n/docs/ @reviewer-b reviewer@example.com @reviewer-a # the docs team\n\n  # @nobody\n/api/ @acme/core @reviewer-c#x @a/b/c @under_score @reviewer-d\n/src/ # @commented-out\n";

        assert_eq!(
            codeowners_of(text),
            ["reviewer-a", "acme/core", "reviewer-b", "reviewer-d"],
            "a login or an org/team only, as a free-text answer must read"
        );
    }

    #[test]
    fn the_trust_question_names_the_clone_and_the_host() {
        let question = trust_question(&repo(), &host(), Path::new(CLONE), &at(NOW));

        assert_eq!(
            serde_json::to_value(&question).unwrap(),
            json!({
                "kind": "confirm", "item": null, "repo": "acme/demo",
                "question": "Trust /home/reviewer-a/src/demo for Workers?",
                "recommended": "Yes",
                "evidence": "Claude Code refuses a `--bg` session in a folder you have not trusted. Yes writes the trust entry on host This machine, as the trust prompt would.",
                "options": ["Yes", "No"], "draft": null, "askedAt": NOW
            })
        );
        assert!(is_trust(&question) && !is_reviewer(&question));
    }

    /// Spec §9.1: an untrusted clone is trusted without a card. The repository waits in
    /// `run.trusting`, before the gate's Yes and past it alike: the entry is written at the
    /// first start in it, which the dispatch's commit sends (final review 1,
    /// `rules::tests::trust`). Nothing is asked and no Item changes.
    #[test]
    fn an_untrusted_clone_is_trusted_without_a_question() {
        let (before, inbox) = waiting();
        let held = read(&before, &inbox, facts(false), NOW).unwrap();
        assert_eq!(
            held.work,
            Vec::<Work>::new(),
            "no write before the gate's Yes"
        );
        assert!(held.state.unwrap().workspace.trusting.contains("acme/demo"));
        let (state, inbox) = passed();

        let patch = read(&state, &inbox, facts(false), NOW).unwrap();

        assert_eq!(patch.work, Vec::<Work>::new(), "the first start sends it");
        assert_eq!(patch.asked, Vec::<QuestionId>::new());
        let next = patch.state.unwrap();
        assert_eq!(next.questions, state.questions, "no new Question");
        assert!(next.workspace.trusting.contains("acme/demo"));
        assert_eq!(next.items, state.items);
    }

    /// The Items of a repository whose trust write is in flight wait for it; the written
    /// entry releases them and empties `run.trusting`.
    #[test]
    fn a_start_waits_while_the_trust_is_written() {
        let (state, mut inbox) = waiting();
        let asked = read(&state, &inbox, facts(false), NOW);
        let writing = landed(&state, &mut inbox, asked);

        assert!(writing.workspace.trusting.contains("acme/demo"));
        assert!(waits_on_repo(&writing, &inbox).contains("acme/demo"));

        let written = wrote(&writing, &inbox, Ok(())).unwrap().state.unwrap();
        let run = &written.workspace;
        assert!(run.trusted.contains("acme/demo"));
        assert!(run.trusting.is_empty());
        assert!(waits_on_repo(&written, &inbox).is_empty());
    }

    /// One automatic write per repository and Run: a write that fails asks today's trust
    /// `confirm`, once, with the reason on the Todo Item; the facts read again send no
    /// second write and ask nothing more.
    #[test]
    fn a_failed_trust_write_asks_the_confirm_once() {
        let (state, mut inbox) = waiting();
        let asked = read(&state, &inbox, facts(false), NOW);
        let writing = landed(&state, &mut inbox, asked);

        let patch = wrote(&writing, &inbox, Err("the key did not hold".to_owned())).unwrap();

        assert_eq!(patch.asked, [QuestionId::new("repo-acme-demo-1").unwrap()]);
        let failed = patch.state.unwrap();
        assert!(is_trust(&failed.questions[&patch.asked[0]]));
        assert!(failed.workspace.trusting.is_empty());
        assert_eq!(
            lines(&failed, "acme-demo-7").last().map(String::as_str),
            Some("trust entry not written: the key did not hold")
        );
        assert!(
            waits_on_repo(&failed, &inbox).contains("acme/demo"),
            "the Items wait for the answer"
        );
        assert_eq!(
            read(&failed, &inbox, facts(false), LATER),
            None,
            "no second write, no second card"
        );
    }

    /// The confirm the failed write asked takes its Yes as before: the write goes out again,
    /// and once written the repository is known trusted.
    #[test]
    fn the_confirm_after_a_failed_write_writes_on_its_yes() {
        let (state, mut inbox) = passed();
        let asked = read(&state, &inbox, facts(false), NOW);
        let writing = landed(&state, &mut inbox, asked);
        let refused = wrote(&writing, &inbox, Err("no home".to_owned()));
        let failed = landed(&writing, &mut inbox, refused);

        let Some(Taking::Taken(yes)) = answer(&failed, &mut inbox, "repo-acme-demo-1", "Yes")
        else {
            panic!("taken");
        };

        // The card names the machine its Yes writes on (P3 Task 7).
        assert_eq!(
            yes.work,
            vec![Work::Trust {
                repo: repo(),
                host: Some(HostName::new("This machine").unwrap()),
            }]
        );
        let known = wrote(&failed, &inbox, Ok(())).unwrap().state.unwrap();
        assert!(known.workspace.trusted.contains("acme/demo"));
        assert!(waits_on_repo(&known, &inbox).is_empty());
    }

    /// A Run read again after a restart while its write was in flight (the queue lost it) and a
    /// start waited for it sends the same write again, and asks nothing; with no start waiting
    /// nothing is sent; a clone the host now trusts is known trusted, with no write.
    #[test]
    fn a_write_in_flight_at_a_restart_is_sent_again() {
        let (state, mut inbox) = passed();
        let asked = read(&state, &inbox, facts(false), NOW);
        let mut writing = landed(&state, &mut inbox, asked);
        assert_eq!(
            read(&writing, &inbox, facts(false), LATER),
            None,
            "no start waits"
        );
        writing
            .items
            .get_mut(&ItemId::new("acme-demo-7").unwrap())
            .unwrap()
            .next = Some(super::WRITES_THE_TRUST.to_owned());

        let again = read(&writing, &inbox, facts(false), LATER).unwrap();
        assert_eq!(again.work, trust_write());
        assert_eq!(again.asked, Vec::<QuestionId>::new());

        let landed_before = read(&writing, &inbox, facts(true), LATER).unwrap();
        assert_eq!(landed_before.work, Vec::<Work>::new());
        let run = landed_before.state.unwrap().workspace;
        assert!(run.trusted.contains("acme/demo") && run.trusting.is_empty());
    }

    /// Under the write guard no trust is written: today's one "would trust" line on the
    /// repository's first `todo` Item, the repository counted trusted for this Run, and the
    /// same facts again (a resume under the guard) do nothing more.
    #[test]
    fn under_the_guard_no_trust_is_written() {
        let (state, inbox) = waiting();

        let patch = read_guarded(&state, &inbox, facts(false), NOW, true).unwrap();

        assert_eq!(patch.work, Vec::<Work>::new(), "no trust write");
        assert_eq!(patch.asked, Vec::<QuestionId>::new());
        let held = patch.state.unwrap();
        let run = &held.workspace;
        assert!(run.trusted.contains("acme/demo") && run.trusting.is_empty());
        assert_eq!(
            lines(&held, "acme-demo-7"),
            [format!("would trust {CLONE}")]
        );
        assert_eq!(
            lines(&held, "acme-demo-8"),
            Vec::<String>::new(),
            "in review"
        );
        assert!(waits_on_repo(&held, &inbox).is_empty());
        assert_eq!(read_guarded(&held, &inbox, facts(false), LATER, true), None);
    }

    /// A lift: the same Run resumed without the guard does not know the clone trusted, and
    /// its facts hold the repository for its write at the first start, still with no card.
    #[test]
    fn past_the_guard_the_held_trust_is_written() {
        let (state, inbox) = passed();
        let mut held = read_guarded(&state, &inbox, facts(false), NOW, true)
            .unwrap()
            .state
            .unwrap();
        held.workspace.trusted.clear();

        let again = read(&held, &inbox, facts(false), LATER).unwrap();

        assert_eq!(again.work, Vec::<Work>::new(), "the first start sends it");
        assert_eq!(again.asked, Vec::<QuestionId>::new());
        let run = again.state.unwrap().workspace;
        assert!(run.trusting.contains("acme/demo"));
    }

    /// A trust `confirm` the Run before asked does not count for this one: the clone waits for
    /// its write, with no card.
    #[test]
    fn a_trust_confirm_of_the_run_before_does_not_count() {
        let (mut state, inbox) = passed();
        state.questions.insert(
            QuestionId::new("repo-acme-demo-1").unwrap(),
            trust_question(
                &repo(),
                &host(),
                Path::new(CLONE),
                &at("2026-11-01T10:00:00.000Z"),
            ),
        );

        let patch = read(&state, &inbox, facts(false), NOW).unwrap();

        assert_eq!(patch.work, Vec::<Work>::new(), "the first start sends it");
        assert_eq!(patch.asked, Vec::<QuestionId>::new());
        let run = patch.state.unwrap().workspace;
        assert!(run.trusting.contains("acme/demo"));
    }

    /// A host that cannot work the repository's Items (no `claude`) gets no trust write: its
    /// ratings fail, so no Worker starts there, and the write would fail too.
    #[test]
    fn a_host_that_cannot_work_the_items_gets_no_trust_write() {
        let (state, inbox) = waiting();
        let unfit = RepoFacts {
            trust: CloneTrust::HostUnfit,
            ..facts(false)
        };

        assert_eq!(read(&state, &inbox, unfit, NOW), None);
    }

    /// The clone the host trusts is known trusted, with no write.
    #[test]
    fn a_trusted_clone_is_known_trusted() {
        let (state, inbox) = waiting();

        let patch = read(&state, &inbox, facts(true), NOW).unwrap();

        assert_eq!(patch.work, Vec::<Work>::new());
        assert!(patch.state.unwrap().workspace.trusted.contains("acme/demo"));
        let known = read(&state, &inbox, facts(true), NOW)
            .unwrap()
            .state
            .unwrap();
        assert_eq!(read(&known, &inbox, facts(true), LATER), None, "known once");
    }

    /// No reviewer card, whatever CODEOWNERS names: the user alone, or no one, asks nothing.
    #[test]
    fn no_reviewer_card_is_asked() {
        let (state, inbox) = waiting();
        for owners in [&["acme-demo"][..], &[], &["reviewer-a"]] {
            let only = RepoFacts {
                codeowners: logins(owners),
                ..facts(true)
            };

            let patch = read(&state, &inbox, only, NOW).unwrap();

            assert_eq!(patch.asked, Vec::<QuestionId>::new(), "{owners:?}");
            assert!(patch.state.unwrap().questions.is_empty(), "{owners:?}");
        }
    }

    /// Review Focus 5: an old store's open trust `confirm` and reviewer `choice` hold the
    /// repository's Items until answered, and the facts read again add nothing (the open
    /// confirm stands for the write).
    #[test]
    fn the_open_cards_of_an_old_store_still_hold_until_answered() {
        let (state, inbox) = with_old_cards();

        assert!(waits_on_repo(&state, &inbox).contains("acme/demo"));
        assert_eq!(read(&state, &inbox, facts(false), LATER), None);
    }

    /// Review Focus 5: an old store's open reviewer `choice` still takes its answer, with no
    /// note, and the repository waits no more for it.
    #[test]
    fn an_open_reviewer_card_of_an_old_store_still_takes_its_answer() {
        let (mut state, mut inbox) = waiting();
        state.questions.insert(
            QuestionId::new("repo-acme-demo-1").unwrap(),
            old_reviewer_card(NOW),
        );
        state.workspace.trusted.insert("acme/demo".to_owned());
        assert!(waits_on_repo(&state, &inbox).contains("acme/demo"));

        let (_, note, text) =
            taken_doc(answer(&state, &mut inbox, "repo-acme-demo-1", "reviewer-b"));

        assert_eq!((note, text.as_str()), (None, "reviewer-b"));
        assert!(waits_on_repo(&state, &inbox).is_empty());
        assert_eq!(
            super::reviewer_answer(&state, &inbox, &repo()),
            Some("reviewer-b")
        );
    }

    /// Final review M4, for an old store's open trust `confirm`: under the guard its Yes writes
    /// no `.claude.json`: one "would trust" line on the repository's first `todo` Item, and the
    /// repository counts as trusted in this Run.
    #[test]
    fn under_the_guard_an_old_trust_yes_writes_a_line_and_no_entry() {
        let (first, mut inbox) = with_old_cards();
        let question = "repo-acme-demo-1";
        let asked_at = first.questions[&QuestionId::new(question).unwrap()].asked_at();
        let id = InboxId::new("1793534700000-answer-trust").unwrap();
        let doc: InboxDoc = serde_json::from_value(json!({
            "kind": "answer", "question": question, "questionAskedAt": asked_at,
            "answer": "Yes", "attachments": [], "at": LATER, "doneAt": null, "note": null
        }))
        .unwrap();

        let taking = in_context_guarded(&at(LATER), &[], true, |ctx| {
            take(&first, &inbox, &id, &doc, ctx, BoardCommit::Landed)
        });

        let Some(Taking::Taken(patch)) = taking else {
            panic!("{taking:?}");
        };
        assert_eq!(patch.work, Vec::<Work>::new(), "no trust write");
        inbox.extend(patch.inbox);
        let held = patch.state.unwrap();
        assert!(held.workspace.trusted.contains("acme/demo"));
        assert_eq!(
            lines(&held, "acme-demo-7"),
            [format!("would trust {CLONE}")]
        );
        assert_eq!(
            lines(&held, "acme-demo-8"),
            Vec::<String>::new(),
            "in review"
        );
    }

    /// An old store's open trust `confirm` answered No is a choice for this Run: the
    /// repository's Todo Items are `blocked` "clone not trusted", and the facts read again
    /// write nothing and ask nothing.
    #[test]
    fn a_repository_with_a_nod_trust_confirm_is_not_written() {
        let (first, mut inbox) = with_old_cards();

        let Some(Taking::Taken(patch)) = answer(&first, &mut inbox, "repo-acme-demo-1", "no ")
        else {
            panic!("taken");
        };
        let after = patch.state.unwrap();
        let todo = &after.items[&ItemId::new("acme-demo-7").unwrap()];
        assert_eq!(todo.class, Class::Blocked);
        assert_eq!(todo.next.as_deref(), Some("clone not trusted"));
        assert_eq!(
            after.items[&ItemId::new("acme-demo-8").unwrap()],
            first.items[&ItemId::new("acme-demo-8").unwrap()]
        );

        assert_eq!(read(&after, &inbox, facts(false), LATER), None);
    }

    /// The taken answer doc of a `Taken` patch: its note and its answer text.
    fn taken_doc(taking: Option<Taking>) -> (Patch, Option<String>, String) {
        let Some(Taking::Taken(patch)) = taking else {
            panic!("taken: {taking:?}");
        };
        let doc = patch.inbox.values().next().unwrap().clone();
        let InboxDoc::Answer { note, answer, .. } = doc else {
            panic!("{doc:?}");
        };
        (patch, note, answer)
    }

    /// An answer the engine does not accept (a trust text that reads neither Yes nor No, a
    /// reviewer that is no option and no login) closes the HUD's card, so the same Question is
    /// asked again under a new id, with `notify`; the one answered stays.
    #[test]
    fn an_answer_not_accepted_asks_the_same_question_again() {
        let (first, inbox) = with_old_cards();

        for (question, text, noted, again) in [
            (
                "repo-acme-demo-1",
                "maybe later",
                "answer Yes or No",
                "repo-acme-demo-3",
            ),
            (
                "repo-acme-demo-2",
                "Ada L. (the lead)",
                "not a GitHub login",
                "repo-acme-demo-3",
            ),
        ] {
            let (patch, note, _) = taken_doc(answer(&first, &mut inbox.clone(), question, text));
            assert_eq!(note.as_deref(), Some(noted), "{question}");
            assert_eq!(patch.asked, [QuestionId::new(again).unwrap()], "{question}");
            let next = patch.state.unwrap();
            let was = &first.questions[&QuestionId::new(question).unwrap()];
            let mut expected = was.clone();
            match &mut expected {
                Question::Confirm { asked_at, .. } | Question::Choice { asked_at, .. } => {
                    *asked_at = at(LATER);
                }
                _ => unreachable!(),
            }
            assert_eq!(next.questions[&patch.asked[0]], expected, "{question}");
            assert_eq!(&next.questions[&QuestionId::new(question).unwrap()], was);
        }
    }

    /// A repository Question answers once: a second answer to it is superseded, whatever it says.
    #[test]
    fn a_second_answer_to_a_taken_repo_question_is_superseded() {
        let (first, mut inbox) = with_old_cards();
        answer(&first, &mut inbox, "repo-acme-demo-1", "Yes").unwrap();
        answer(&first, &mut inbox, "repo-acme-demo-2", "reviewer-b").unwrap();

        for (question, text) in [
            ("repo-acme-demo-1", "No"),
            ("repo-acme-demo-2", "reviewer-a"),
        ] {
            let (patch, note, _) = taken_doc(answer(&first, &mut inbox, question, text));
            assert_eq!(note.as_deref(), Some("superseded"), "{question}");
            assert_eq!(patch.state, None, "{question}");
            assert!(
                patch.work.is_empty() && patch.asked.is_empty(),
                "{question}"
            );
        }
    }

    /// A reviewer answer is kept as the login it reads as: trimmed.
    #[test]
    fn a_reviewer_answer_is_stored_trimmed() {
        let (first, mut inbox) = with_old_cards();

        let (_, note, text) = taken_doc(answer(
            &first,
            &mut inbox,
            "repo-acme-demo-2",
            "  reviewer-b \n",
        ));

        assert_eq!(note, None);
        assert_eq!(text, "reviewer-b");
    }
}
