//! The Research flow (user-flow P4 Task 7, D5, D7): a session that investigates and writes no
//! code, and ends on a REPORT card (`Question::Report`, board 5.6). It replaced the hand-off:
//! the hand-off rule's text is its step R1's "Your instructions" (the schema 9 migration).
//!
//! This module owns the rules; `rules`, `answers` and `dispatch` call them, and `work/` does the
//! I/O (the read of the issue's comments, the comment, the issues).
//!
//! - **R1 Investigate.** A rated Research Item with an issue first reads the issue's comments
//!   ([`research_reads`], [`Work::ReadReport`]): the engine's report comment found there
//!   ([`REPORT_MARKER`]) makes the card's `posted` true. Then the dispatch starts the Research
//!   session (the Agent of `Role::Cause`, `gh-<n>-cause`) with [`prompt`]: an Agent place, the
//!   usage hold, the pause, step R1's Ask me card, and under the write guard a "would start"
//!   line, as every Agent start. A request Item (no issue) runs it too, with no read.
//! - **R2 Report.** The session's last message is the report ([`parse`]: `Question:`,
//!   `Findings:`, `Evidence:` and `Next:`, the last line [`REPORT_DONE`]); a report with no
//!   findings says what it checked ([`found_nothing`]). It is kept on the Item
//!   (`Item.research`, engine-only) and asked as the REPORT card ([`ask`], id
//!   `<item>-report`), built from the Item: `text` is exactly what Post as a comment posts
//!   ([`text`], with the marker), `made` and `posted` what is done (Ruling R23).
//! - **The answers** (R16, R17, R23; [`answer_refusal`] at `inbox.add`, `invalid`; [`answered`]
//!   when taken): `Make issues` with `ticked` makes one issue per ticked step not made yet
//!   ([`Work::CreateIssues`]), `Post as a comment` (only with an issue, not posted yet) posts
//!   [`text`] ([`Work::Comment`]), `Done` ends the Item (`done`, no PR) and cleans up its
//!   worktree (D7: no KEEP card unless it holds a commit). The first two close the card and
//!   record the write on the Item in the same commit (`Research.pending`); the result asks the
//!   card again under the same id with a later `askedAt` ([`issue_made`], each issue's result
//!   as it lands, R24; [`commented`]). A
//!   refused write asks it with `made` and `posted` unchanged; under the write guard each write
//!   is a "would" line and changes neither.
//! - **Once only.** An answer doc sent twice is one doc, and the second taking finds no open
//!   card. A restart between the answer and the result ([`lost`]): the comment is never posted
//!   on a guess (the issue's comments are read for the marker first, the hand-off's key); the
//!   issues not landed are looked for first (Ruling R24: the repository's issues the engine's
//!   login made since the answer, [`Work::FindIssues`], each body's key line
//!   `<!-- jarvis: research <item> next <i> -->`): a found one fills `made`, only the rest is
//!   made ([`issues_found`]). A retry waits while a write is in flight ([`write_in_flight`]), and
//!   a write the stored pause holds is not lost.
//! - **Shared.** The Make issues write, its record and its recovery are `make_issues`'s, which
//!   the Brainstorm flow's DESIGN card uses too (Ruling R25).
//! - **D7.** No push, PR, Checks, review or QA work is ever made for a Research Item: its only
//!   start is the session, and its only writes are the three above.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::HudState;
use super::WriteOutcome;
use super::clean_up;
use super::dispatch::WAITS_FOR_ANSWER;
use super::flow::StepSettings;
use super::flow::{self, FlowKind};
use super::github::{FoundIssue, IssueComment, Opened, could_not_comment, marked, would_comment};
use super::hold::NewIssue;
use super::ids::{InboxId, ItemId, QuestionId, Timestamp};
use super::inbox::InboxDoc;
use super::item::{Class, Item, ItemNumber, WorkerState, has_live_worker};
use super::make_issues::{self, Entry, IssuesWrite, held_by_the_pause, would_create};
use super::prompt::{self, Frame, PromptStep};
use super::question::Question;
use super::rules::{Patch, Work};
use super::template::TemplateError;

// The Research session's prompt is the frame `engine/prompts/research.frame.md` around step
// R1's editable text (`engine/prompts/research.md`, D15). The frame's names are `n`, `repo`,
// `clone`, `facts` and `issue`.

/// The last line of a Research session's turn that holds its report.
pub(crate) const REPORT_DONE: &str = "REPORT: done";

/// The REPORT card's answer that makes issues of the ticked next steps.
pub const MAKE_ISSUES: &str = "Make issues";

/// The REPORT card's answer that posts the report on the Item's issue.
pub const POST_AS_A_COMMENT: &str = "Post as a comment";

/// The REPORT card's answer that ends the Item.
pub const DONE: &str = "Done";

/// The last line of the report comment Jarvis posts: an HTML comment, which GitHub does not
/// show, so a later read finds the report on the issue (the comment's once-only key).
pub(crate) const REPORT_MARKER: &str = "<!-- jarvis: research -->";

/// The `next` of a rated Research Item before the start card's Yes starts its session.
pub(crate) const RESEARCH_WAITS_FOR_GATE: &str = "research: waits for the gate";

/// The `next` of a Research Item while the engine reads its issue's comments: the dispatch
/// holds it, so its session never starts before the read lands.
pub(crate) const RESEARCH_READING: &str = "research: reading the issue's comments";

/// The history line of a Research session's turn that holds a report.
pub(crate) const REPORT_READY: &str = "research: report ready";

/// The `next` and history line of a Research Item the user ended with Done.
pub(crate) const RESEARCH_DONE: &str = "research done";

/// What leads the `next` of an Item whose issue's comments could not be read.
const COULD_NOT_READ: &str = "could not read #";

/// The `next` of a hand-off Item whose cause Agent ran at the upgrade to schema 9 (D5): it is
/// blocked, its Agent stopped by the first commit ([`migrated_stops`]), and RETRY starts it as
/// Research.
pub const HAND_OFF_IS_RESEARCH: &str = "hand-off is now Research";

/// A Research session's report (board 5.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// The question the research answers.
    pub question: String,
    /// What it found; [`found_nothing`]'s line when it found nothing.
    pub findings: Vec<String>,
    /// The evidence: files, commands, links; what it checked.
    pub evidence: Vec<String>,
    /// The next steps it proposes, each short enough to be an issue's title.
    pub next: Vec<String>,
}

/// A write the REPORT card's answer started, recorded in the commit that closes the card, so
/// a restart knows what was in flight (Ruling R23).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ResearchWrite {
    /// Make issues of these next steps (indices into the report's `next`; `make_issues`).
    Issues(IssuesWrite),
    /// Post the report on the issue.
    Comment,
}

/// What a next step of a report is called in the lines of its Make issues.
const NEXT_STEP: Entry = Entry {
    one: "next step",
    many: "next steps",
};

/// A Research Item's state (`Item.research`, engine-only): the REPORT card is built from it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Research {
    /// The session's report; none before it reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<Report>,
    /// Parallel to the report's `next`: the number of the issue made from that step.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub made: Vec<Option<u64>>,
    /// Whether the report is on the Item's issue (posted, or found there by a read).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub posted: bool,
    /// The write in flight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<ResearchWrite>,
    /// When the REPORT card was last asked: a card asked again is later, so an answer to the
    /// one before never answers it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_at: Option<Timestamp>,
}

/// What the Research session's prompt is filled from.
#[derive(Debug, Clone)]
pub(crate) struct ResearchInput<'a> {
    /// The Item's number.
    pub n: &'a ItemNumber,
    /// `owner/name`.
    pub repo: &'a str,
    /// The clone the session's worktree is under.
    pub clone: &'a Path,
    /// `{facts}`: the Item as the rating read it (its title, TLDR and links).
    pub facts: String,
    /// `{issue}`: the issue's text the start read, fenced as data (`worker::issue_text`).
    pub issue: String,
    /// Step R1's settings: its full prompt, and its "Your instructions" (the hand-off rule's
    /// text after the migration) under their heading (D15).
    pub step: &'a StepSettings,
}

/// The Research session's prompt (`prompt::compose`) filled from `input`, in one pass.
///
/// # Errors
///
/// [`TemplateError::Missing`] when the template holds a name the input has no value for.
pub(crate) fn prompt(input: ResearchInput<'_>) -> Result<String, TemplateError> {
    let frame = Frame::of(PromptStep::Research)
        .with("n", input.n.to_string())
        .with("repo", input.repo)
        .with("clone", input.clone.display().to_string())
        .with("facts", input.facts)
        .with("issue", input.issue);
    prompt::compose(PromptStep::Research, input.step, &frame)
}

/// Whether `item` runs the Research flow: the kind of its flow (`flow::kind_of_item`, Ruling
/// R21: never the id), so a user's copy of Research is one before its first start too.
#[must_use]
pub(crate) fn is_research(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &Item,
) -> bool {
    flow::kind_of_item(state, inbox, item) == FlowKind::Research
}

/// Whether Item `item`'s session reported: its REPORT card is asked, or its write runs. The
/// dispatch starts no second session for it.
#[must_use]
pub(crate) fn has_report(item: &Item) -> bool {
    item.research
        .as_ref()
        .is_some_and(|research| research.report.is_some())
}

/// The findings line of a report that found nothing: what it checked, from its evidence.
#[must_use]
pub(crate) fn found_nothing(evidence: &[String]) -> String {
    format!("Found nothing. It checked: {}.", evidence.join("; "))
}

/// The section a report's line opens, and the text after its colon.
fn section(line: &str) -> Option<(usize, &str)> {
    ["Question:", "Findings:", "Evidence:", "Next:"]
        .iter()
        .enumerate()
        .find_map(|(at, lead)| line.strip_prefix(lead).map(|rest| (at, rest.trim())))
}

/// The report of a Research session's ended turn (`last_text`): `Some(Ok)` when its last
/// non-empty line is [`REPORT_DONE`] and the text above it holds a `Question:` and, under
/// `Findings:`, `Evidence:` and `Next:`, its lists (a line led by `- ` or `* `, or a plain one);
/// with no findings, [`found_nothing`]. `Some(Err)` names what the report lacks: a question, or
/// both findings and evidence. None when the last line is another.
#[must_use]
pub(crate) fn parse(last_text: &str) -> Option<Result<Report, String>> {
    let body = last_text.trim_end();
    let (above, last) = body.rsplit_once('\n').unwrap_or(("", body));
    if last.trim() != REPORT_DONE {
        return None;
    }
    let mut question = String::new();
    let mut lists: [Vec<String>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    let mut open = None;
    for line in above.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let Some((at, rest)) = section(line) {
            open = Some(at);
            if at == 0 {
                rest.clone_into(&mut question);
            } else if !rest.is_empty() {
                lists[at - 1].push(rest.to_owned());
            }
            continue;
        }
        let item = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .unwrap_or(line)
            .trim();
        match open {
            Some(0) if question.is_empty() => item.clone_into(&mut question),
            Some(0) => {
                question.push(' ');
                question.push_str(item);
            }
            Some(at) => lists[at - 1].push(item.to_owned()),
            None => {}
        }
    }
    let [mut findings, evidence, next] = lists;
    if question.is_empty() {
        return Some(Err("the report names no question".to_owned()));
    }
    if findings.is_empty() {
        if evidence.is_empty() {
            return Some(Err(
                "the report has no findings and says nothing it checked".to_owned(),
            ));
        }
        findings.push(found_nothing(&evidence));
    }
    Some(Ok(Report {
        question,
        findings,
        evidence,
        next,
    }))
}

/// The `next` of an Item whose session ended on `BLOCKED: <reason>`.
#[must_use]
pub(crate) fn research_blocked(reason: &str) -> String {
    format!("research: {reason}")
}

/// One list of the report's text: a heading and a line per entry.
fn list(out: &mut String, heading: &str, entries: &[String]) {
    if entries.is_empty() {
        return;
    }
    out.push_str("\n\n### ");
    out.push_str(heading);
    for entry in entries {
        out.push_str("\n- ");
        out.push_str(entry);
    }
}

/// The report as the engine posts it (R18): the Markdown body and, as its last line,
/// [`REPORT_MARKER`]. The REPORT card shows it and Copy copies it.
#[must_use]
pub(crate) fn text(report: &Report) -> String {
    let mut out = format!("**Question:** {}", report.question);
    list(&mut out, "Findings", &report.findings);
    list(&mut out, "Evidence", &report.evidence);
    list(&mut out, "Next steps", &report.next);
    out.push_str("\n\n");
    out.push_str(REPORT_MARKER);
    out
}

/// Whether the report comment is on the issue already: a comment by `me` whose last non-empty
/// line is [`REPORT_MARKER`] (the comment's once-only key).
#[must_use]
pub fn posted(comments: &[IssueComment], me: &str) -> bool {
    marked(comments, me, REPORT_MARKER)
}

/// The once-only key of the issue made from next step `index` of Item `item`: the last line of
/// its body.
#[must_use]
pub(crate) fn issue_key_line(item: &ItemId, index: usize) -> String {
    format!("<!-- jarvis: research {item} next {index} -->")
}

/// The issue Make issues makes from next step `index` of `item`'s report (`id`).
fn new_issue(id: &ItemId, item: &Item, report: &Report, index: usize) -> Option<NewIssue> {
    let title = report.next.get(index)?.clone();
    let from = match item.n {
        ItemNumber::Int(n) => format!("From the research of #{n}"),
        ItemNumber::Text(_) => "From a research by Jarvis".to_owned(),
    };
    let body = format!(
        "{from}: {}\n\n### Findings\n{}\n\n{}",
        report.question,
        report
            .findings
            .iter()
            .map(|finding| format!("- {finding}"))
            .collect::<Vec<_>>()
            .join("\n"),
        issue_key_line(id, index)
    );
    Some(NewIssue {
        repo: item.repo_name()?,
        title,
        body,
    })
}

/// The REPORT card of Item `id`, built from its `research`, asked at `asked_at`; none before
/// the session reported.
#[must_use]
pub(crate) fn card(id: &ItemId, research: &Research, asked_at: &Timestamp) -> Option<Question> {
    let report = research.report.as_ref()?;
    let mut made = research.made.clone();
    made.resize(report.next.len(), None);
    Some(Question::Report {
        item: Some(id.clone()),
        question: report.question.clone(),
        findings: report.findings.clone(),
        evidence: report.evidence.clone(),
        next: report.next.clone(),
        text: text(report),
        made,
        posted: research.posted,
        asked_at: asked_at.clone(),
    })
}

/// Whether `question` (id `qid`) is a REPORT card.
#[must_use]
pub(crate) fn is_report(qid: &QuestionId, question: &Question) -> bool {
    matches!(question, Question::Report { item: Some(item), .. } if *qid == QuestionId::of_report(item))
}

/// A time strictly after the card's last asking and no earlier than `now`, so an answer to the
/// card before never answers the new one.
fn later_than(after: Option<&Timestamp>, now: &Timestamp) -> Timestamp {
    match after {
        Some(after) => {
            Timestamp::from_epoch_millis(now.epoch_millis().max(after.epoch_millis() + 1))
        }
        None => now.clone(),
    }
}

/// Asks Item `id`'s REPORT card in `state` (again, under the same id, with a later `askedAt`
/// than `before`, its last asking), `next` [`WAITS_FOR_ANSWER`]; the id, or none with no
/// report.
pub(crate) fn ask(
    state: &mut HudState,
    id: &ItemId,
    before: Option<&Timestamp>,
    now: &Timestamp,
) -> Option<QuestionId> {
    let qid = QuestionId::of_report(id);
    let item = state.items.get_mut(id)?;
    let research = item.research.as_mut()?;
    let asked_at = later_than(before.or(research.asked_at.as_ref()), now);
    let question = card(id, research, &asked_at)?;
    research.asked_at = Some(asked_at);
    item.next = Some(WAITS_FOR_ANSWER.to_owned());
    state.questions.insert(qid.clone(), question);
    Some(qid)
}

/// The session's turn ended on `report`: kept on the Item (`made` all empty) and the REPORT
/// card asked, the line [`REPORT_READY`]; a `posted` the read found stays. The card's id.
pub(crate) fn reported(
    state: &mut HudState,
    id: &ItemId,
    report: Report,
    now: &Timestamp,
) -> Option<QuestionId> {
    let item = state.items.get_mut(id)?;
    let posted = item
        .research
        .as_ref()
        .is_some_and(|research| research.posted);
    let asked_at = item
        .research
        .as_ref()
        .and_then(|research| research.asked_at.clone());
    item.research = Some(Research {
        made: vec![None; report.next.len()],
        report: Some(report),
        posted,
        pending: None,
        asked_at,
    });
    item.add_line(now, REPORT_READY.to_owned());
    ask(state, id, None, now)
}

/// Whether a write of Item `item`'s REPORT card is in flight (`Research.pending`): a `retry`
/// is refused while it is, so its record, and its result, stay (Ruling R23).
#[must_use]
pub(crate) fn write_in_flight(item: &Item) -> bool {
    item.research
        .as_ref()
        .is_some_and(|research| research.pending.is_some())
}

/// Whether a new report of Item `item` may replace its report (a message resumed the session
/// before any answer): no issue was made from it, no write runs, and no report is on the issue.
/// A report on the issue blocks the replacement whether this report was posted or the read
/// before the session found one there: the card would then offer a text that differs from the
/// one on the issue, and could not post the new one (`posted`).
#[must_use]
pub(crate) fn may_report_again(item: &Item) -> bool {
    item.research.as_ref().is_none_or(|research| {
        research.pending.is_none() && !research.posted && research.made.iter().all(Option::is_none)
    })
}

/// What the REPORT card's answer is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Make issues of these ticked steps.
    MakeIssues(Vec<usize>),
    /// Post as a comment.
    Post,
    /// Done.
    Done,
}

/// The answer the words `answer` (and `ticked`) are on `research`'s card of Item `item`, or
/// every reason it is refused, one per line (R16, R17, R23).
///
/// # Errors
///
/// The reasons: not one of the three answers, a clarify, Make issues with no ticked step, a
/// step out of range, named twice or made already, Post as a comment with no issue or posted.
pub(crate) fn read_answer(
    item: &Item,
    answer: &str,
    clarify: bool,
    ticked: &[usize],
) -> Result<Answer, String> {
    let words = answer.trim();
    let said = |option: &str| words.eq_ignore_ascii_case(option);
    if clarify {
        return Err(super::answers::ONE_OF_ITS_OPTIONS.to_owned());
    }
    let research = item.research.as_ref();
    let next = research
        .and_then(|research| research.report.as_ref())
        .map_or(0, |report| report.next.len());
    if said(MAKE_ISSUES) {
        let mut reasons = Vec::new();
        if ticked.is_empty() {
            reasons.push("Make issues needs the ticked next steps".to_owned());
        }
        if item.repo_name().is_none() {
            reasons.push(format!("Make issues needs a repository: {}", item.repo));
        }
        let mut seen = BTreeSet::new();
        for index in ticked {
            if !seen.insert(*index) {
                reasons.push(format!("next step {index} is ticked twice"));
            } else if *index >= next {
                reasons.push(format!("the card has no next step {index}"));
            } else if let Some(Some(number)) = research.and_then(|r| r.made.get(*index)) {
                reasons.push(format!("next step {index} is made already: #{number}"));
            }
        }
        return if reasons.is_empty() {
            Ok(Answer::MakeIssues(ticked.to_vec()))
        } else {
            Err(reasons.join("\n"))
        };
    }
    if said(POST_AS_A_COMMENT) {
        if item.issue_key().is_none() {
            return Err("Post as a comment needs an issue: copy the report as text".to_owned());
        }
        if research.is_some_and(|research| research.posted) {
            return Err("the report is on the issue already".to_owned());
        }
        return Ok(Answer::Post);
    }
    if said(DONE) {
        return Ok(Answer::Done);
    }
    Err(format!(
        "the REPORT card takes {MAKE_ISSUES}, {POST_AS_A_COMMENT} or {DONE}"
    ))
}

/// Why the `answer` doc `doc` (id `id`) to an open REPORT card of `state` is refused at
/// `inbox.add` (`invalid`): [`read_answer`]'s reasons. None for any other doc, a doc already in
/// `inbox` (a resend is the same doc), or one to a card gone or asked again (its taking notes
/// it superseded).
#[must_use]
pub fn answer_refusal(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
) -> Option<String> {
    let InboxDoc::Answer {
        question,
        answer,
        clarify,
        ticked,
        ..
    } = doc
    else {
        return None;
    };
    if inbox.contains_key(id) {
        return None;
    }
    let asked = state.questions.get(question)?;
    if !is_report(question, asked) || !super::answers::answers(doc, question, asked) {
        return None;
    }
    let item = state.items.get(asked.item()?)?;
    read_answer(item, answer, *clarify, ticked).err()
}

/// The `next` of an Item while its issues are made.
#[must_use]
fn making(count: usize) -> String {
    make_issues::making("research", count)
}

/// The `next` of an Item while its report is posted.
pub(crate) const POSTING_THE_REPORT: &str = "research: posting the report";

/// What the taken answer `answer` on Item `id`'s REPORT card commits (the card closes in every
/// case): Make issues and Post as a comment record their write on the Item and send it; Done
/// ends the Item `done` with no PR and cleans up its worktrees (under the write guard
/// `guarded`, "would" lines). None when the Item is gone.
pub(crate) fn answered(
    state: &HudState,
    id: &ItemId,
    answer: Answer,
    guarded: bool,
    now: &Timestamp,
) -> Option<Patch> {
    let mut next = state.clone();
    next.questions.remove(&QuestionId::of_report(id));
    let was = state.items.get(id)?;
    let report = was.research.as_ref()?.report.clone()?;
    let mut work = Vec::new();
    let item = next.items.get_mut(id)?;
    match answer {
        Answer::MakeIssues(ticked) => {
            let issues: Vec<(usize, NewIssue)> = ticked
                .iter()
                .filter_map(|index| Some((*index, new_issue(id, was, &report, *index)?)))
                .collect();
            item.next = Some(making(issues.len()));
            item.research.as_mut()?.pending = Some(ResearchWrite::Issues(IssuesWrite::new(
                issues.iter().map(|(index, _)| *index).collect(),
                now,
            )));
            work.push(Work::CreateIssues {
                item: id.clone(),
                issues,
            });
        }
        Answer::Post => {
            let key = was.issue_key()?;
            item.next = Some(POSTING_THE_REPORT.to_owned());
            item.research.as_mut()?.pending = Some(ResearchWrite::Comment);
            work.push(Work::Comment {
                item: id.clone(),
                key,
                body: text(&report),
            });
        }
        Answer::Done => {
            item.class = Class::Done;
            item.next = Some(RESEARCH_DONE.to_owned());
            item.add_line(now, RESEARCH_DONE.to_owned());
            let began_at = state.workspace.began_at();
            work = clean_up::no_pr_clean_ups(&mut next, id, guarded, began_at, now);
        }
    }
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// What the result of the issue of next step `index` of Item `id`'s Make issues commits (Ruling
/// R24: each lands as it comes, so a crash in the middle keeps the numbers made;
/// `make_issues::land`): made, its `made` is set (the line "made issue #<m> from next step
/// <i>"); held by the write guard, it is counted, no `made`; refused, its reason a line and no
/// `made`. The step leaves the pending write. Once none is left (or at the loop's `last`), the
/// write is no longer pending, the guard's count is one [`would_create`] line, and the REPORT
/// card is asked again. None when the Item does not wait on that step (a stale result).
#[must_use]
pub(crate) fn issue_made(
    state: &HudState,
    id: &ItemId,
    index: usize,
    outcome: &Result<Opened, String>,
    last: bool,
    now: &Timestamp,
) -> Option<Patch> {
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let research = item.research.as_mut()?;
    let Some(ResearchWrite::Issues(write)) = research.pending.as_mut() else {
        return None;
    };
    let landed = make_issues::land(write, &mut research.made, index, outcome, last, NEXT_STEP)?;
    if landed.done {
        research.pending = None;
    }
    if let Some(line) = landed.line {
        item.add_line(now, line);
    }
    if !landed.done {
        return Some(Patch {
            state: Some(next),
            ..Patch::default()
        });
    }
    if landed.held > 0 {
        item.add_line(now, would_create(landed.held));
    }
    let asked = ask(&mut next, id, None, now);
    Some(Patch {
        state: Some(next),
        asked: asked.into_iter().collect(),
        ..Patch::default()
    })
}

/// What the read of the issues the engine's login made since Item `id`'s Make issues answer
/// commits, after a restart (Ruling R24): each pending step whose key line
/// ([`issue_key_line`]) is in a found issue's body has its `made` set (the line "found issue
/// #<m> of next step <i>") and leaves the pending write; the steps left are made again
/// ([`Work::CreateIssues`]). With none left, or a read that failed (its line; nothing is made on
/// a guess, as P3's create), the write is no longer pending and the REPORT card is asked again.
/// None when the Item waits on no issues.
#[must_use]
pub(crate) fn issues_found(
    state: &HudState,
    id: &ItemId,
    found: &Result<Vec<FoundIssue>, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let was = state.items.get(id)?;
    let research = was.research.as_ref()?;
    let Some(ResearchWrite::Issues(write)) = &research.pending else {
        return None;
    };
    let report = research.report.clone()?;
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let research = item.research.as_mut()?;
    let make_issues::Found { lines, left } = make_issues::found(
        &write.ticked,
        &mut research.made,
        found,
        |index| issue_key_line(id, index),
        NEXT_STEP,
    );
    let issues: Vec<(usize, NewIssue)> = left
        .iter()
        .filter_map(|index| Some((*index, new_issue(id, was, &report, *index)?)))
        .collect();
    if let Some(ResearchWrite::Issues(write)) = research.pending.as_mut() {
        write
            .ticked
            .retain(|index| issues.iter().any(|(left, _)| left == index));
    }
    let more = !issues.is_empty();
    if !more {
        research.pending = None;
    }
    for line in lines {
        item.add_line(now, line);
    }
    let mut work = Vec::new();
    let mut asked = Vec::new();
    if more {
        item.next = Some(making(issues.len()));
        work.push(Work::CreateIssues {
            item: id.clone(),
            issues,
        });
    } else {
        asked.extend(ask(&mut next, id, None, now));
    }
    Some(Patch {
        state: Some(next),
        work,
        asked,
        ..Patch::default()
    })
}

/// What the result of Item `id`'s report comment on issue `#number` commits: posted sets
/// `posted` ("commented on #<n>"); held by the guard, "would comment on #<n>"; refused, its
/// line; the write no longer pending, and the REPORT card asked again. None when the Item
/// waits on no comment.
#[must_use]
pub(crate) fn commented(
    state: &HudState,
    id: &ItemId,
    number: u32,
    outcome: &Result<WriteOutcome, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let was = state.items.get(id)?.research.as_ref()?;
    if was.pending != Some(ResearchWrite::Comment) {
        return None;
    }
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let research = item.research.as_mut()?;
    research.pending = None;
    let line = match outcome {
        Ok(WriteOutcome::Sent) => {
            research.posted = true;
            super::github::commented(number)
        }
        Ok(WriteOutcome::Guarded) => would_comment(number),
        Err(reason) => could_not_comment(number, reason),
    };
    item.add_line(now, line);
    let asked = ask(&mut next, id, None, now);
    Some(Patch {
        state: Some(next),
        asked: asked.into_iter().collect(),
        ..Patch::default()
    })
}

/// The `next` and history line of an Item whose issue #`n`'s comments did not read; `retry`
/// reads them again.
#[must_use]
pub(crate) fn could_not_read(n: u32, reason: &str) -> String {
    format!("{COULD_NOT_READ}{n}'s comments: {reason}")
}

/// Whether `next` says the Item waits on the read of its issue's comments: in flight
/// ([`RESEARCH_READING`]) or failed ([`could_not_read`]). The dispatch holds it either way.
#[must_use]
pub(crate) fn waits_on_read(next: &str) -> bool {
    next == RESEARCH_READING || (next.starts_with(COULD_NOT_READ) && next.contains("'s comments: "))
}

/// The history line of a report the read found on issue #`n`.
fn found_line(n: u32) -> String {
    format!("the report is on #{n} already")
}

/// The read of the issue's comments of each rated `todo` Research Item in `state` (only `only`
/// when given) before its session starts: its `next` [`RESEARCH_READING`], which the dispatch
/// holds, and a [`Work::ReadReport`]. Not for an Item with a live Worker, one that reported
/// ([`has_report`]), one read already (its `research` set), nor a request's (no issue). The
/// Board commit runs it over every Item, a rating's landing and a `changeFlow` to Research over
/// its Item.
pub(crate) fn research_reads(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    only: Option<&ItemId>,
) -> Vec<Work> {
    let mut work = Vec::new();
    let research: BTreeSet<ItemId> = state
        .items
        .iter()
        .filter(|(_, item)| is_research(state, inbox, item))
        .map(|(id, _)| id.clone())
        .collect();
    for (id, item) in &mut state.items {
        if only.is_some_and(|only| only != id)
            || item.class != Class::Todo
            || item.tier.is_none()
            || !research.contains(id)
            || has_live_worker(item)
            || item.research.is_some()
            || item.next.as_deref().is_some_and(waits_on_read)
        {
            continue;
        }
        let Some(key) = item.issue_key() else {
            continue;
        };
        item.next = Some(RESEARCH_READING.to_owned());
        work.push(Work::ReadReport {
            item: id.clone(),
            key,
        });
    }
    work
}

/// What the read of Item `id`'s issue comments commits (`posted`: whether the report comment
/// is there). Before the session ([`RESEARCH_READING`] on a `todo` Item): found, the Item's
/// `research` says `posted` (its card offers no second post); either way `next` is cleared and
/// the dispatch starts the session. After a restart lost a comment's result (the comment
/// pending): found, `posted` and the card asked again; not there, the report posted
/// ([`Work::Comment`]). Not read: `next` and a line [`could_not_read`] (before the session; a
/// `retry` reads again), or after a restart the card asked again with the line (the user may
/// post again). None when the Item waits on no read.
#[must_use]
pub(crate) fn report_read(
    state: &HudState,
    id: &ItemId,
    posted: &Result<bool, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let was = state.items.get(id)?;
    let number = was.n.int()?;
    let pending = was
        .research
        .as_ref()
        .is_some_and(|research| research.pending == Some(ResearchWrite::Comment));
    let before = was.class == Class::Todo
        && was.next.as_deref() == Some(RESEARCH_READING)
        && !has_report(was);
    if !pending && !before {
        return None;
    }
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let mut work = Vec::new();
    let mut asked = None;
    if before {
        match posted {
            Ok(found) => {
                item.research = Some(Research {
                    posted: *found,
                    ..Research::default()
                });
                if *found {
                    item.add_line(now, found_line(number));
                }
                item.next = None;
            }
            Err(reason) => {
                let line = could_not_read(number, reason);
                item.next = Some(line.clone());
                item.add_line(now, line);
            }
        }
    } else {
        match posted {
            Ok(false) => {
                let report = item.research.as_ref()?.report.clone()?;
                let key = item.issue_key()?;
                item.next = Some(POSTING_THE_REPORT.to_owned());
                work.push(Work::Comment {
                    item: id.clone(),
                    key,
                    body: text(&report),
                });
            }
            Ok(true) => {
                let research = item.research.as_mut()?;
                research.posted = true;
                research.pending = None;
                item.add_line(now, found_line(number));
                asked = ask(&mut next, id, None, now);
            }
            Err(reason) => {
                item.research.as_mut()?.pending = None;
                item.add_line(now, could_not_read(number, reason));
                asked = ask(&mut next, id, None, now);
            }
        }
    }
    Some(Patch {
        state: Some(next),
        work,
        asked: asked.into_iter().collect(),
        ..Patch::default()
    })
}

/// What a restart commits for each Research write in flight (Rulings R23 and R24), one the
/// stored pause holds aside (Resume sends it): a comment is never posted on a guess, its
/// issue's comments are read for the marker first ([`Work::ReadReport`], the write still
/// pending: [`report_read`] takes it); the issues not landed are found first, the repository's
/// issues made since the answer read for their key lines ([`Work::FindIssues`], the write still
/// pending: [`issues_found`] fills `made` and makes only the rest). None when no write is in
/// flight.
#[must_use]
pub(crate) fn lost(state: &HudState) -> Option<Patch> {
    let work: Vec<Work> = state
        .items
        .iter()
        .filter(|(id, item)| write_in_flight(item) && !held_by_the_pause(state, id))
        .filter_map(
            |(id, item)| match item.research.as_ref()?.pending.as_ref()? {
                ResearchWrite::Comment => Some(Work::ReadReport {
                    item: id.clone(),
                    key: item.issue_key()?,
                }),
                ResearchWrite::Issues(write) => Some(Work::FindIssues {
                    item: id.clone(),
                    repo: item.repo_name()?,
                    since: write.since.clone(),
                }),
            },
        )
        .collect();
    (!work.is_empty()).then(|| Patch {
        work,
        ..Patch::default()
    })
}

/// The first commit after the upgrade to schema 9 (D5): each Item the migration blocked with
/// [`HAND_OFF_IS_RESEARCH`] whose cause Agent still lives has it stopped (`Work::Stop`), its
/// Worker no longer live. None when there is none.
#[must_use]
pub(crate) fn migrated_stops(state: &HudState) -> Option<Patch> {
    let mut next = state.clone();
    let mut work = Vec::new();
    for (id, item) in &mut next.items {
        if item.next.as_deref() != Some(HAND_OFF_IS_RESEARCH) {
            continue;
        }
        let Some(worker) = item.worker.as_mut().filter(|worker| worker.state.is_live()) else {
            continue;
        };
        worker.pending = None;
        worker.state = WorkerState::Failed;
        if let Some(job) = worker.id.clone() {
            work.push(Work::Stop {
                item: id.clone(),
                id: job,
                then: None,
            });
        }
    }
    (next != *state).then(|| Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

#[cfg(test)]
mod tests;
