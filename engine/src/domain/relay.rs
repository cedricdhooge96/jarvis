//! The relay rules (spec §4): what the user's Allow, Deny, answer, message and QA result
//! become for a Worker. Pure: the Run reads the row and the transcript, stages the files and
//! runs the resume; these rules decide the Question, the outcome, the argv and the stdin text.
//!
//! - **The permission relay** (user-flow P2 Task 6, no terminal). A Worker held on a tool call
//!   (`held_call::held`: the transcript's pending call, else the job state's `needs`) gets a
//!   `permission` Question ([`permission_question`]): the call's kind and target (Ruling R11),
//!   its rules joined for display, and the Always field's start. The user's `approval` lands
//!   on the row as it is then ([`on_approval`]): moved on, held on another call, or still on
//!   that call, which is relayed: Allow as a named copy in the worktree with the session lock,
//!   the repository's permission mode and allow rules, and `--allowedTools <r1> <r2> --`
//!   ([`relay_argv`], `held_call::rule_for`), or, for a Question with no rule (a glob, another
//!   call, the same call held again after an Allow), in Safe auto until the next step (D12);
//!   with [`approved_text`]. Deny is a resume with [`denied_text`].
//! - **The per-Item queue** (Ruling 2B-P4): the untaken answers to the Item's Worker
//!   Questions and its messages ([`queued`]), quoted as the user's words after the lead
//!   ([`queue_text`], Ruling 2B-P13); each answer a delivery carries writes its history line
//!   ([`answer_sent_line`], issue #143); an answer taken while the Worker's turn runs writes
//!   its own line at once ([`answer_waits_line`]).
//! - **The `qa:` lines** of a `qa` answer ([`qa_lines`], [`qa_answer_text`]) and of the QA
//!   author's `none` ([`qa_none_text`]), and the lead of a message to a Worker that waits at
//!   its open QA card ([`qa_wait_text`], issue #86).
//!
//! Every note and sentence is here, as a `const` or a small `fn` (Ruling 2B-P12).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::HudState;
use super::agents::Turn;
use super::allow_list::SessionPermissions;
use super::answers::{
    NO_BATCH_IS_OPEN, NO_BATCH_IS_OPEN_SCHEMA_7, ONE_OF_ITS_OPTIONS, answers, approves,
};
use super::cli_agent::{CliAgent, SessionLock};
use super::commands::ITEM_SKIPPED;
use super::gateway::DeviceName;
use super::guard::NOTHING_SENT;
use super::held_call::{Grant, HeldCall, always_for, rule_for};
use super::ids::{InboxId, ItemId, QuestionId, Timestamp};
use super::inbox::{Decision, InboxDoc};
use super::question::Question;
use super::repo_setup::PermissionMode;
use super::routing::Tier;
use super::worker::{WorkerName, is_input_wait, resume_argv};

/// An Item's note, and the inbox doc's, when neither a Worker nor a branch is there to
/// deliver to.
pub(crate) const NO_WORKER_NO_BRANCH: &str = "no worker and no branch";

/// The note of a `qa` answer whose lines are not `QA<k> PASS`, `QA<k> FAIL: <note>` or
/// `QA<k> NOT TESTABLE: <reason>` ([`qa_lines`]).
pub(crate) const NOT_A_QA_RESULT: &str = "not a QA result";

/// The `next` of an Item whose Worker's `QA:` line waits for the QA author's plan.
pub(crate) const WAITS_FOR_QA_PLAN: &str = "waits for the QA plan";

/// The `next` of an Item whose `qa` Question waits for the user's tests.
pub(crate) const WAITS_FOR_YOUR_QA: &str = "waits for your QA";

/// The lead of a delivery to a Worker that waits at its open QA card on `QA: <url> @ <sha>`
/// (issue #86): the user's words follow it, and the QA verdict comes later.
#[must_use]
pub(crate) fn qa_wait_text(url: &str, sha: &str) -> String {
    format!(
        "You still wait for the user's QA verdict on {url} @ {sha}: the QA card stays open. \
         Act on the user's words below if they ask for it (for example, restart the dev \
         server), but commit nothing. Then end your turn with a short reply and no result \
         line; the QA verdict comes in a later message."
    )
}

/// The Item's `next` while the row read of an `approval` gave up and waits for the next poll.
#[must_use]
pub(crate) fn relay_unread(name: &WorkerName) -> String {
    format!("the approval could not read {name}'s row: tries again")
}

/// The approval doc's note after an Allow's relay.
#[must_use]
pub(crate) fn allowed_note(name: &WorkerName) -> String {
    format!("allowed, {name} resumed")
}

/// The approval doc's note after a Deny's relay.
#[must_use]
pub(crate) fn denied_note(name: &WorkerName) -> String {
    format!("denied, {name} resumed")
}

/// The Item's history line of a relayed decision: `allowed: <command>`, `allowed in safe
/// auto until the next step: <command>` for an Allow with no rule (D12), or `denied:
/// <command>`, and ` (remote: <device>)` after it when a paired device sent the approval (its
/// `via`, Ruling RB-1). The notes ([`allowed_note`], [`denied_note`]) never name the device:
/// three rules compare a note to them by equality.
#[must_use]
pub(crate) fn decided_line(
    decision: Decision,
    grant: Option<&Grant>,
    command: &str,
    via: Option<&DeviceName>,
) -> String {
    let verb = match (decision, grant) {
        (Decision::Allow, Some(Grant::SafeAuto)) => SAFE_AUTO_LINE,
        (Decision::Allow, _) => "allowed",
        (Decision::Deny, _) => "denied",
    };
    match via {
        Some(device) => format!("{verb}: {command} (remote: {device})"),
        None => format!("{verb}: {command}"),
    }
}

/// The approval doc's note when the Worker no longer waits on a call.
#[must_use]
pub(crate) fn no_longer_waits(name: &WorkerName) -> String {
    format!("{name} no longer waits")
}

/// The approval doc's note when the Worker waits on a call other than the approved one.
#[must_use]
pub(crate) fn now_waits_on_another_call(name: &WorkerName) -> String {
    format!("{name} now waits on another call")
}

/// The note of an answer or a message delivered to the Worker.
#[must_use]
pub(crate) fn sent_to(name: &WorkerName) -> String {
    format!("sent to {name}")
}

/// The history line of the user's `answer` to a Worker's Question that a Relay carried to
/// Worker `name` (issue #143): "answered: <its first sentence> (sent to <name>)".
#[must_use]
pub(crate) fn answer_sent_line(answer: &str, name: &WorkerName) -> String {
    format!("answered: {} ({})", reply_line(answer), sent_to(name))
}

/// The history line of the user's `answer` to a Worker's Question taken while Worker `name`'s
/// turn runs (issue #143): "answered: <its first sentence> (waits for <name>'s turn to end)".
/// [`answer_sent_line`] follows once a Relay carries it.
#[must_use]
pub(crate) fn answer_waits_line(answer: &str, name: &WorkerName) -> String {
    format!(
        "answered: {} ({})",
        reply_line(answer),
        waits_for_turn(name)
    )
}

/// The note and history line of a message that resumed a `failed` Worker (Ruling 2B-U4).
#[must_use]
pub(crate) fn resumed(name: &WorkerName) -> String {
    format!("resumed {name}")
}

/// The Item's `next` while a message that would start a Worker on its branch waits for this
/// Run's gate Yes (Ruling 2B-U11).
pub(crate) const WAITS_FOR_THE_GATE: &str = "a message waits for the gate";

/// The Item's `next` while a message that would start a Worker on PR #`number`'s branch waits
/// for a read of the PR to find that branch (final wave T4).
#[must_use]
pub(crate) fn waits_for_its_branch(number: u32) -> String {
    format!("{BRANCH_WAIT}{number}'s branch")
}

/// The lead of [`waits_for_its_branch`].
pub(crate) const BRANCH_WAIT: &str = "a message waits for a read of PR #";

/// The most characters [`reply_line`] keeps.
const REPLY_CHARS: usize = 200;

/// The history line of a reply with no result line (Ruling 2B-U10), after "<name>: ": the
/// text's words on one line, its first sentence (to the first `.`, `!` or `?` that ends a
/// word), else its first 200 characters.
#[must_use]
pub(crate) fn reply_line(text: &str) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = one_line.chars().collect();
    let end = chars
        .iter()
        .enumerate()
        .find(|&(at, c)| {
            matches!(c, '.' | '!' | '?') && chars.get(at + 1).is_none_or(|next| *next == ' ')
        })
        .map_or(chars.len(), |(at, _)| at + 1);
    chars.into_iter().take(end.min(REPLY_CHARS)).collect()
}

/// The note of a message that started a new Worker on the Item's branch.
#[must_use]
pub(crate) fn new_agent(name: &WorkerName, branch: &str) -> String {
    format!("new agent {name} on {branch}")
}

/// The Item's `next` while a queued doc waits for its Worker's turn to end.
#[must_use]
pub(crate) fn waits_for_turn(name: &WorkerName) -> String {
    format!("waits for {name}'s turn to end")
}

/// The history line's verb of an Allow with no rule (D12): the agent runs in Safe auto until
/// its next step.
const SAFE_AUTO_LINE: &str = "allowed in safe auto until the next step";

/// The `reason` of the `permission` Question of a call held again right after the user
/// Allowed it (Ruling 2B-P3, F10's pipe case): its rule did not clear it, so this Allow runs
/// the agent in Safe auto until its next step.
pub(crate) const HELD_AGAIN: &str = "The agent waits on the same call again after your Allow: \
     the rule did not clear it. Allow lets this agent run in safe auto until its next step.";

/// The `reason` of the `permission` Question of agent `name` held on a call Jarvis cannot read
/// (`HeldCall::Unread`, Ruling R32): its Allow runs it in Safe auto until its next step (D12).
#[must_use]
pub(crate) fn unread_reason(name: &WorkerName) -> String {
    format!(
        "{name} waits on a call Jarvis cannot read. Allow lets this agent run in safe auto until \
         its next step."
    )
}

/// How the `rule` of a `permission` Question joins the call's rules for display.
const RULES_JOINED: &str = ", ";

/// The `permission` Question of Worker `name` (its current job id `id`, Ruling 2B-U8) of
/// `item` held on `call` in `cwd` (the transcript call's folder, else the Worker's worktree),
/// asked at `now`: the call's kind and target (Ruling R11), its `reason` (the call's own
/// description, when the transcript holds it), its rules for an Allow in `worktree` joined
/// for display ([`rule_for`]) and the Always field's start ([`always_for`]). `again`: the same
/// call held again after an Allow, which asks with no rule and no Always, its reason
/// [`HELD_AGAIN`] (the next fallback, D12).
#[must_use]
pub(crate) fn permission_question(
    (item, name, id): (&ItemId, &WorkerName, Option<&str>),
    call: &HeldCall,
    (cwd, worktree): (&str, &Path),
    reason: Option<String>,
    again: bool,
    now: &Timestamp,
) -> Question {
    let (rule, always, reason) = if again {
        (None, None, Some(HELD_AGAIN.to_owned()))
    } else if *call == HeldCall::Unread {
        (None, None, Some(unread_reason(name)))
    } else {
        (
            rule_for(call, worktree).map(|rules| rules.join(RULES_JOINED)),
            always_for(call),
            reason,
        )
    };
    Question::Permission {
        item: Some(item.clone()),
        repo: None,
        agent: name.as_str().to_owned(),
        agent_id: id.map(str::to_owned),
        tool: call.tool().to_owned(),
        command: call.command().to_owned(),
        cwd: cwd.to_owned(),
        reason,
        add_dir: None,
        rule,
        always,
        asked_at: now.clone(),
    }
}

/// The reason a transcript's pending call gives itself: its input's `description`, when a
/// string.
#[must_use]
pub(crate) fn reason_of(input: &Value) -> Option<String> {
    input
        .get("description")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Whether `question` is a `permission` Question about `call`: the same kind and the same
/// target as the card shows them ([`HeldCall::tool`], [`HeldCall::command`]), whether the
/// call was read from the transcript or from the job state's `needs`.
#[must_use]
pub(crate) fn same_call(question: &Question, call: &HeldCall) -> bool {
    matches!(question, Question::Permission { tool, command, .. }
        if tool == call.tool() && command == call.command())
}

/// The taken `approval` docs of Item `item`'s `permission` Questions in `state`, each
/// matched to its Question as it was asked ([`approves`]): the Question's id, its `agent`
/// and the doc.
fn decisions<'a>(
    state: &'a HudState,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    item: &'a ItemId,
) -> impl Iterator<Item = (&'a QuestionId, &'a str, &'a InboxDoc)> {
    state
        .questions
        .iter()
        .filter_map(move |(qid, question)| match question {
            Question::Permission {
                item: Some(of),
                agent,
                ..
            } if of == item => Some((qid, agent.as_str(), question)),
            _ => None,
        })
        .flat_map(move |(qid, agent, question)| {
            inbox
                .values()
                .filter(move |doc| doc.done_at().is_some() && approves(doc, qid, question))
                .map(move |doc| (qid, agent, doc))
        })
}

/// Whether the `approval` `doc` of Worker `agent`'s `permission` Question decides it: it waits
/// for its relay (untaken), or was relayed ([`allowed_note`], [`denied_note`]). One taken with
/// a why-not ([`no_longer_waits`], `superseded`, ...) relayed nothing.
#[must_use]
pub(crate) fn relays_the_decision(doc: &InboxDoc, agent: &str) -> bool {
    let InboxDoc::Approval { note, .. } = doc else {
        return false;
    };
    if doc.done_at().is_none() {
        return true;
    }
    let Some(name) = WorkerName::new(agent) else {
        return false;
    };
    let note = note.as_deref();
    note == Some(allowed_note(&name).as_str()) || note == Some(denied_note(&name).as_str())
}

/// The Item's relayed `permission` Questions (Ruling 2B-P3), each with its decision: those
/// still in the state whose `approval` doc was relayed (its note [`allowed_note`] or
/// [`denied_note`]); a later wait on a call [`same_call`] to one of them asks a new card, with
/// no rule after an Allow ([`HELD_AGAIN`]).
#[must_use]
pub(crate) fn relayed_questions(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> Vec<(QuestionId, Decision)> {
    let mut relayed: Vec<(QuestionId, Decision)> = decisions(state, inbox, item)
        .filter_map(|(qid, agent, doc)| {
            let name = WorkerName::new(agent)?;
            let InboxDoc::Approval {
                decision,
                note: Some(note),
                ..
            } = doc
            else {
                return None;
            };
            let relayed = match decision {
                Decision::Allow => allowed_note(&name),
                Decision::Deny => denied_note(&name),
            };
            (*note == relayed).then(|| (qid.clone(), *decision))
        })
        .collect();
    relayed.dedup();
    relayed
}

/// Whether the newest relayed `approval` (by `doneAt`; noted [`allowed_note`] or
/// [`denied_note`], so a superseded one is none) among Item `item`'s `permission` Questions
/// is a Deny (Ruling 2B-U7: a `BLOCKED:` right after it blocks the Item).
#[must_use]
pub(crate) fn denied_last(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> bool {
    decisions(state, inbox, item)
        .filter_map(|(_, agent, doc)| {
            let name = WorkerName::new(agent)?;
            let InboxDoc::Approval {
                decision,
                note: Some(note),
                ..
            } = doc
            else {
                return None;
            };
            let relayed = match decision {
                Decision::Allow => allowed_note(&name),
                Decision::Deny => denied_note(&name),
            };
            (*note == relayed).then_some((doc.done_at().cloned(), *decision))
        })
        .max_by_key(|(done_at, _)| done_at.clone())
        .is_some_and(|(_, decision)| decision == Decision::Deny)
}

/// How an Allow's relay text begins ([`approved_text`]).
const APPROVED_LEAD: &str = "The user approved on the HUD exactly this call: ";

/// How a Deny's relay text begins ([`denied_text`]).
const DENIED_LEAD: &str = "The user denied ";

/// The stdin text of an Allow's relay.
#[must_use]
pub(crate) fn approved_text(command: &str) -> String {
    format!("{APPROVED_LEAD}{command}. Run it now, then continue your task.")
}

/// The stdin text of a Deny's relay.
#[must_use]
pub(crate) fn denied_text(command: &str) -> String {
    format!(
        "{DENIED_LEAD}{command} on the HUD. Continue without it, or end with `BLOCKED: <reason>`."
    )
}

/// The decision a resume of `text` with `grant` relays: an Allow's (a grant, or
/// [`approved_text`]), a Deny's ([`denied_text`]); none for any other resume.
#[must_use]
pub(crate) fn relayed_decision(text: &str, grant: Option<&Grant>) -> Option<Decision> {
    if grant.is_some() || text.starts_with(APPROVED_LEAD) {
        Some(Decision::Allow)
    } else if text.starts_with(DENIED_LEAD) {
        Some(Decision::Deny)
    } else {
        None
    }
}

/// The Item's `next` and history line when the stop or the resume that relays the user's
/// `decision` to `name` failed (`reason`): the doc's note "allowed, <name> resumed" stands
/// (a note is never rewritten), so the Item says it.
#[must_use]
pub(crate) fn did_not_reach(decision: Decision, name: &WorkerName, reason: &str) -> String {
    let word = match decision {
        Decision::Allow => "Allow",
        Decision::Deny => "Deny",
    };
    format!("the {word} did not reach {name}: {reason}")
}

/// The argv of an Allow's relay: the named copy in the worktree ([`resume_argv`], with the
/// session's `lock`, F9, and the repository's `permissions`, P2 Task 5). With rules, then
/// `--allowedTools <r1> <r2> --`: the flag takes many values, so `--` always ends them (a rule,
/// like the allow rules in `--settings`, holds a command's text, F10). With
/// [`Grant::SafeAuto`], no rule and `--permission-mode auto` in place of the repository's
/// mode (D12): the next resume passes its mode again. None for a sessionId the resume's argv
/// refuses.
#[must_use]
pub(crate) fn relay_argv(
    session_id: &str,
    name: &WorkerName,
    tier: Option<Tier>,
    agent: CliAgent,
    lock: &SessionLock,
    permissions: &SessionPermissions,
    grant: &Grant,
) -> Option<Vec<String>> {
    match grant {
        Grant::Rules(rules) => {
            let mut argv = resume_argv(session_id, name, tier, agent, lock, permissions)?;
            argv.push("--allowedTools".to_owned());
            argv.extend(rules.iter().cloned());
            argv.push("--".to_owned());
            Some(argv)
        }
        Grant::SafeAuto => {
            let auto = SessionPermissions {
                mode: PermissionMode::SafeAuto,
                ..permissions.clone()
            };
            resume_argv(session_id, name, tier, agent, lock, &auto)
        }
    }
}

/// What an `approval` of a `permission` Question does, by the Worker's row and transcript as
/// they are when it lands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Approval {
    /// The Worker no longer waits on a call: the user answered in a terminal, or it moved on.
    MovedOn,
    /// The Worker waits on another call: a new Question for it.
    AnotherCall,
    /// The Worker still waits on the decided call: relay it, an Allow with its grant.
    Relay {
        /// The call as the card shows it ([`HeldCall::command`]).
        command: String,
        /// What an Allow passes: the call's rules when the Question named a rule, else Safe
        /// auto until the next step (D12: the asked Question decides, so a card asked with no
        /// rule never relays one); none on a Deny.
        grant: Option<Grant>,
    },
}

/// What the user's `decision` on `question` does, by the Worker's `turn` and the call it
/// holds (`held`, `held_call::held`): a turn mid-way or ended, or a wait with no held call,
/// has moved on; a held call that is not [`same_call`] is another call; else the call is
/// relayed, an Allow with the rules of the call for a copy in `worktree`.
#[must_use]
pub(crate) fn on_approval(
    question: &Question,
    turn: &Turn,
    held: Option<&HeldCall>,
    decision: Decision,
    worktree: &Path,
) -> Approval {
    let held = match turn {
        Turn::WaitsOnUser(_) => held,
        Turn::Working | Turn::Settled | Turn::Ended => None,
    };
    let Some(call) = held else {
        return Approval::MovedOn;
    };
    if !same_call(question, call) {
        return Approval::AnotherCall;
    }
    let asked_a_rule = matches!(question, Question::Permission { rule: Some(_), .. });
    Approval::Relay {
        command: call.command().to_owned(),
        grant: match decision {
            Decision::Allow if asked_a_rule => {
                Some(rule_for(call, worktree).map_or(Grant::SafeAuto, Grant::Rules))
            }
            Decision::Allow => Some(Grant::SafeAuto),
            Decision::Deny => None,
        },
    }
}

/// One of the user's queued docs, as the Worker reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Words {
    /// An answer to one of the Worker's Questions.
    Answer {
        /// The Question's text.
        question: String,
        /// The answer's text.
        answer: String,
        /// Its attachments where the host staged them (the Run's `fill_resume` fills them).
        staged: Vec<PathBuf>,
    },
    /// A message for the Item.
    Message {
        /// The message's text.
        text: String,
        /// Its attachments where the host staged them.
        staged: Vec<PathBuf>,
    },
}

impl Words {
    /// The doc quoted as the user's words, with its staged paths after.
    fn quoted(&self) -> String {
        let (mut text, staged) = match self {
            Self::Answer {
                question,
                answer,
                staged,
            } => (
                format!("The user answered your question \"{question}\" on the HUD: \"{answer}\""),
                staged,
            ),
            Self::Message { text, staged } => {
                (format!("The user wrote on the HUD: \"{text}\""), staged)
            }
        };
        if !staged.is_empty() {
            let paths: Vec<String> = staged
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            text.push_str(" Attached: ");
            text.push_str(&paths.join(", "));
        }
        text
    }
}

/// The stdin text of a delivery: `lead` first (an approved, denied or `qa:` text; none when
/// empty), then each doc in order quoted as the user's words, every part apart by a blank
/// line (Ruling 2B-P13). The user's quotes are left as they are: the text goes on stdin.
#[must_use]
pub(crate) fn queue_text(lead: &str, items: &[Words]) -> String {
    let lead = (!lead.is_empty()).then(|| lead.to_owned());
    lead.into_iter()
        .chain(items.iter().map(Words::quoted))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The [`Words`] of `doc`, with no staged path yet: an answer, with the text of the Question
/// it answers as asked in `state`; a message. None for any other doc, and for an answer whose
/// Question the state no longer holds as it was asked.
#[must_use]
pub(crate) fn words_of(doc: &InboxDoc, state: &HudState) -> Option<Words> {
    match doc {
        InboxDoc::Answer {
            question, answer, ..
        } => {
            let asked = state
                .questions
                .get(question)
                .filter(|asked| answers(doc, question, asked))?;
            Some(Words::Answer {
                question: asked.text(),
                answer: answer.clone(),
                staged: Vec::new(),
            })
        }
        InboxDoc::Message { text, .. } => Some(Words::Message {
            text: text.clone(),
            staged: Vec::new(),
        }),
        _ => None,
    }
}

/// Whether `question` is a Worker's own Question: a `text` Question, or a `choice` (a yes or
/// no, or the Worker's own options, issue #62), whose `evidence` is
/// [`asked_by_worker`](super::worker::asked_by_worker)'s form: `asked by worker ` and a
/// Worker name (and what it checked, issue #79, `worker::asker`), or its input wait's
/// (`worker::is_input_wait`, user-flow P2 Task 6), or a Brainstorm session's card (`brainstorm::is_card`, P4 Task 8): its answer is queued for the
/// Worker, and the wait's resume delivers it.
#[must_use]
pub(crate) fn is_workers_question(question: &Question) -> bool {
    // A Brainstorm session's question, approaches or DESIGN card (P4 Task 8): its answer goes
    // back to the session (a DESIGN card's next step is taken at once, so only a change waits).
    if is_input_wait(question) || super::brainstorm::is_card(question) {
        return true;
    }
    let (Question::Text { evidence, .. } | Question::Choice { evidence, .. }) = question else {
        return false;
    };
    super::worker::asker(evidence).is_some()
}

/// The docs queued for Item `item`'s Worker, in `at` order (the id on a tie): the untaken,
/// non-clarify `answer` docs to the Item's Worker Questions, each matched to its Question as
/// it was asked ([`answers`]), and the untaken `message` docs for the Item.
#[must_use]
pub(crate) fn queued<'a>(
    state: &HudState,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> Vec<(InboxId, &'a InboxDoc)> {
    let mut docs: Vec<(InboxId, &InboxDoc)> = inbox
        .iter()
        .filter(|(_, doc)| doc.done_at().is_none())
        .filter(|(_, doc)| match doc {
            InboxDoc::Message { item: of, .. } => of == item,
            InboxDoc::Answer {
                question, clarify, ..
            } => {
                !clarify
                    && state.questions.get(question).is_some_and(|asked| {
                        asked.item() == Some(item)
                            && is_workers_question(asked)
                            && answers(doc, question, asked)
                    })
            }
            _ => false,
        })
        .map(|(id, doc)| (id.clone(), doc))
        .collect();
    docs.sort_by(|(a_id, a), (b_id, b)| (a.at(), a_id).cmp(&(b.at(), b_id)));
    docs
}

/// One line of a `qa` answer: a test's verdict and the tester's note on it (issue #82).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum QaLine {
    /// `QA<k> PASS`, or `QA<k> PASS: <note>`: the test's id and the tester's note, if any.
    Pass(String, Option<String>),
    /// `QA<k> FAIL: <note>`: the test's id and the note.
    Fail(String, String),
    /// `QA<k> NOT TESTABLE: <reason>`: the tester could not run the test, and why. It is no
    /// pass and no fail: it asks the Worker for no fix, and the PR body lists it apart.
    NotTestable(String, String),
}

impl QaLine {
    /// The line as the HUD wrote it.
    fn line(&self) -> String {
        match self {
            Self::Pass(id, None) => format!("{id} PASS"),
            Self::Pass(id, Some(note)) => format!("{id} PASS: {note}"),
            Self::Fail(id, note) => format!("{id} FAIL: {note}"),
            Self::NotTestable(id, reason) => format!("{id} NOT TESTABLE: {reason}"),
        }
    }

    /// The line's note, when it has one that a next line may go on.
    fn note_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::Pass(_, note) => note.as_mut(),
            Self::Fail(_, note) | Self::NotTestable(_, note) => Some(note),
        }
    }
}

/// The lines of a `qa` answer: one per non-empty line, `QA<k> PASS` (or `QA<k> PASS: <note>`),
/// `QA<k> FAIL: <note>` or `QA<k> NOT TESTABLE: <reason>` (`k` digits; a FAIL's note and a
/// NOT TESTABLE's reason not blank, a blank PASS note no note). A line of no such form right
/// after a line with a note (or its continuation) is the rest of that note, joined by a line
/// break: the HUD's `qaAnswer` keeps a note typed over several lines as it is. Anything else,
/// or no line, is [`NOT_A_QA_RESULT`].
///
/// # Errors
/// [`NOT_A_QA_RESULT`] when a line is of no such form nor a note's continuation, or the
/// answer has none.
pub(crate) fn qa_lines(answer: &str) -> Result<Vec<QaLine>, &'static str> {
    let mut lines: Vec<QaLine> = Vec::new();
    for line in answer
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        if let Some(parsed) = qa_line(line) {
            lines.push(parsed);
        } else if let Some(note) = lines.last_mut().and_then(QaLine::note_mut) {
            note.push('\n');
            note.push_str(line);
        } else {
            return Err(NOT_A_QA_RESULT);
        }
    }
    if lines.is_empty() {
        return Err(NOT_A_QA_RESULT);
    }
    Ok(lines)
}

/// One trimmed line as a [`QaLine`], else none.
fn qa_line(line: &str) -> Option<QaLine> {
    let (id, rest) = line.split_once(' ')?;
    let digits = id.strip_prefix("QA")?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let id = id.to_owned();
    if rest == "PASS" {
        return Some(QaLine::Pass(id, None));
    }
    if let Some(note) = rest.strip_prefix("PASS:") {
        let note = note.trim();
        return Some(QaLine::Pass(
            id,
            (!note.is_empty()).then(|| note.to_owned()),
        ));
    }
    let (note, verdict): (&str, fn(String, String) -> QaLine) =
        if let Some(note) = rest.strip_prefix("FAIL:") {
            (note, QaLine::Fail)
        } else {
            (rest.strip_prefix("NOT TESTABLE:")?, QaLine::NotTestable)
        };
    let note = note.trim();
    (!note.is_empty()).then(|| verdict(id, note.to_owned()))
}

/// Whether an answer taken with `note` relayed nothing, so its Question is still open to the
/// next answer: [`NOT_A_QA_RESULT`] (not read as a QA result), and
/// [`NO_BATCH_IS_OPEN`](super::answers::NO_BATCH_IS_OPEN) (taken while no batch was live, or
/// in a store of schema 7 its old words; a Worker's `qa` Question a new batch carried waits for
/// an answer still), [`ONE_OF_ITS_OPTIONS`] (a free answer or a clarify a card of fixed
/// options refused, Ruling R10 of P4), [`ITEM_SKIPPED`] (taken as its Item ended), and
/// [`NOTHING_SENT`] (taken under the write guard: the same batch resumed without it takes the
/// next answer).
#[must_use]
pub(crate) fn relayed_nothing(note: Option<&str>) -> bool {
    matches!(
        note,
        Some(
            NOT_A_QA_RESULT
                | NO_BATCH_IS_OPEN
                | NO_BATCH_IS_OPEN_SCHEMA_7
                | ONE_OF_ITS_OPTIONS
                | ITEM_SKIPPED
                | NOTHING_SENT
        )
    )
}

/// The untaken, non-clarify answers to Item `item`'s `qa` Questions, as each was asked
/// ([`answers`]): the ones [`qa_relay`] would relay, and that an Item's end takes.
#[must_use]
pub(crate) fn queued_qa_answers<'a>(
    state: &HudState,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> Vec<(InboxId, &'a InboxDoc)> {
    inbox
        .iter()
        .filter(|(_, doc)| {
            doc.done_at().is_none() && matches!(doc, InboxDoc::Answer { clarify: false, .. })
        })
        .filter(|(_, doc)| {
            state.questions.iter().any(|(qid, asked)| {
                matches!(asked, Question::Qa { .. })
                    && asked.item() == Some(item)
                    && answers(doc, qid, asked)
            })
        })
        .map(|(id, doc)| (id.clone(), doc))
        .collect()
}

/// The `qa` answer a Worker's ended turn at `QA: <url> @ <sha>` relays (Task 8): the
/// untaken, non-clarify answer to Item `item`'s newest `qa` Question, as it was asked
/// ([`answers`]), that [`qa_lines`] reads, the oldest first; none when that Question was
/// planned for another line (its `env`), or an answer to it was relayed already (taken with
/// any note but those [`relayed_nothing`] names).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QaRelay {
    /// The answer doc relayed.
    pub doc: InboxId,
    /// Its lines; none for the user's Skip QA (issue #77).
    pub lines: Vec<QaLine>,
    /// The other untaken answers to the same Question that read as QA results: superseded by
    /// this relay.
    pub later: Vec<InboxId>,
}

/// The [`QaRelay`] of Item `item`'s Worker at its `QA: <url> @ <sha>` line, if any.
#[must_use]
pub(crate) fn qa_relay(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    url: &str,
    sha: &str,
) -> Option<QaRelay> {
    let (qid, asked) = state
        .questions
        .iter()
        .filter(|(_, question)| question.item() == Some(item))
        .filter(|(_, question)| matches!(question, Question::Qa { .. }))
        .max_by_key(|(_, question)| question.asked_at())?;
    let Question::Qa { env, .. } = asked else {
        return None;
    };
    if env.url != url || env.sha != sha {
        return None;
    }
    let to_it = |doc: &&InboxDoc| {
        matches!(doc, InboxDoc::Answer { clarify: false, .. }) && answers(doc, qid, asked)
    };
    let relayed = inbox.values().filter(to_it).any(|doc| match doc {
        InboxDoc::Answer {
            done_at: Some(_),
            note,
            ..
        } => !relayed_nothing(note.as_deref()),
        _ => false,
    });
    if relayed {
        return None;
    }
    let mut waiting: Vec<(&InboxId, &InboxDoc, Vec<QaLine>)> = inbox
        .iter()
        .filter(|(_, doc)| doc.done_at().is_none() && to_it(doc))
        .filter_map(|(id, doc)| match doc {
            // Issue #77: Skip QA is an answer with no line: it relays as `qa: none`.
            InboxDoc::Answer { answer, .. } if super::qa_need::is_skip(answer) => {
                Some((id, doc, Vec::new()))
            }
            InboxDoc::Answer { answer, .. } => Some((id, doc, qa_lines(answer).ok()?)),
            _ => None,
        })
        .collect();
    waiting.sort_by(|(a_id, a, _), (b_id, b, _)| (a.at(), *a_id).cmp(&(b.at(), *b_id)));
    let mut waiting = waiting.into_iter();
    let (doc, _, lines) = waiting.next()?;
    Some(QaRelay {
        doc: doc.clone(),
        lines,
        later: waiting.map(|(id, _, _)| id.clone()).collect(),
    })
}

/// The lead of a `qa` answer's relay: `qa: pass` and the lines when no line fails (a NOT
/// TESTABLE line asks for no fix, issue #82), else `qa:` and the lines; each line as written,
/// its note with it, unquoted (the HUD's, not the user's free text).
#[must_use]
pub(crate) fn qa_answer_text(lines: &[QaLine]) -> String {
    let no_fail = !lines.iter().any(|line| matches!(line, QaLine::Fail(..)));
    let head = if no_fail { "qa: pass" } else { "qa:" };
    std::iter::once(head.to_owned())
        .chain(lines.iter().map(QaLine::line))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text a [`QaRelay`] resumes the Worker with: [`qa_answer_text`] of its lines, or, for
/// the user's Skip QA (no line, issue #77), [`qa_none_text`] that the user skipped it.
#[must_use]
pub(crate) fn qa_relay_text(relay: &QaRelay) -> String {
    if relay.lines.is_empty() {
        qa_none_text(super::qa_need::YOU_SKIPPED)
    } else {
        qa_answer_text(&relay.lines)
    }
}

/// The relay of the QA author's `none`: `qa: none, <sentence>`.
#[must_use]
pub(crate) fn qa_none_text(sentence: &str) -> String {
    format!("qa: none, {sentence}")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use serde_json::{Value, json};

    use super::{
        Approval, NO_WORKER_NO_BRANCH, NOT_A_QA_RESULT, QaLine, WAITS_FOR_QA_PLAN,
        WAITS_FOR_YOUR_QA, Words, allowed_note, approved_text, denied_note, denied_text,
        is_workers_question, new_agent, no_longer_waits, now_waits_on_another_call, on_approval,
        permission_question, qa_answer_text, qa_lines, qa_none_text, queue_text, queued, reason_of,
        relay_argv, resumed, same_call, sent_to, waits_for_turn, words_of,
    };
    use crate::domain::agents::{Turn, WaitingFor};
    use crate::domain::allow_list::SessionPermissions;
    use crate::domain::carry::examples::{item, question, state};
    use crate::domain::cli_agent::{AgentHooks, CliAgent, SessionLock};
    use crate::domain::examples::{at, cell, item_id};
    use crate::domain::held_call::{Grant, HeldCall, from_needs, from_transcript};
    use crate::domain::transcript::PendingCall;
    use crate::domain::worker::{WorkerName, resume_argv, start_argv};
    use crate::domain::{Decision, InboxDoc, InboxId, Question, Timestamp};

    const ASKED: &str = "2026-11-05T09:30:00Z";

    fn gh17() -> WorkerName {
        WorkerName::new("gh-17").unwrap()
    }

    /// The lock of a session on a host whose home is `/home/u`.
    fn lock() -> SessionLock {
        SessionLock::on_host(std::path::Path::new("/home/u"))
    }

    /// The built-in defaults' permissions: Safe auto, no allow rule.
    fn auto() -> SessionPermissions {
        SessionPermissions::default()
    }

    /// The `--settings` value's env of `argv`, parsed.
    fn settings_env(argv: &[String]) -> serde_json::Value {
        let at = argv.iter().position(|arg| arg == "--settings").unwrap();
        serde_json::from_str::<serde_json::Value>(&argv[at + 1]).unwrap()["env"].clone()
    }

    /// `argv` with `--settings <settings>` before its `--permission-mode`.
    fn with_settings(argv: Vec<String>, settings: &str) -> Vec<String> {
        let at = argv
            .iter()
            .position(|arg| arg == "--permission-mode")
            .unwrap();
        let mut argv = argv;
        argv.splice(at..at, ["--settings".to_owned(), settings.to_owned()]);
        argv
    }

    /// Task 4a: the three Tiers stored before the routing keep their Worker's argvs and the
    /// gate's line word for word, as hand-written literals (not built from `CliAgent`): the
    /// start, the resume copy, the relay (here, the one place a Worker's `--allowedTools` rule
    /// is named), and the plan's entry.
    #[test]
    fn the_three_old_tiers_keep_their_worker_argvs() {
        let rule = "Bash(npm test)";
        for (word, model, effort) in [
            ("sonnet/medium", "sonnet", "medium"),
            ("sonnet/high", "sonnet", "high"),
            ("opus/medium", "opus", "medium"),
        ] {
            let tier = cell(word);
            let start: Vec<String> = [
                "claude",
                "--bg",
                "--name",
                "gh-17",
                "--worktree",
                "gh-17",
                "--model",
                model,
                "--effort",
                effort,
                "--permission-mode",
                "auto",
            ]
            .map(str::to_owned)
            .into();
            let settings =
                CliAgent::Claude.session_settings(Some(tier), &lock(), &[], &[], AgentHooks::Off);
            let start: Vec<String> = with_settings(start, &settings);
            let started = start_argv(&gh17(), tier, CliAgent::Claude, &lock(), &auto());
            assert_eq!(started, start, "{word}");
            assert_eq!(settings_env(&started)["CLAUDE_CODE_EFFORT_LEVEL"], effort);
            assert_eq!(
                settings_env(&started)["CLAUDE_CODE_DISABLE_ADVISOR_TOOL"],
                "1"
            );
            let copy: Vec<String> = [
                "claude",
                "--bg",
                "--resume",
                "s-1",
                "--name",
                "gh-17",
                "--model",
                model,
                "--effort",
                effort,
                "--permission-mode",
                "auto",
            ]
            .map(str::to_owned)
            .into();
            let copy = with_settings(copy, &settings);
            assert_eq!(
                resume_argv(
                    "s-1",
                    &gh17(),
                    Some(tier),
                    CliAgent::Claude,
                    &lock(),
                    &auto()
                ),
                Some(copy.clone()),
                "{word}"
            );
            let relay: Vec<String> = copy
                .into_iter()
                .chain(["--allowedTools", rule, "--"].map(str::to_owned))
                .collect();
            assert_eq!(
                relay_argv(
                    "s-1",
                    &gh17(),
                    Some(tier),
                    CliAgent::Claude,
                    &lock(),
                    &auto(),
                    &Grant::Rules(vec![rule.to_owned()])
                ),
                Some(relay),
                "{word}"
            );
        }
    }

    /// Ledger minor (Task 8): an answer taken `item skipped` relayed nothing, as one taken
    /// `not a QA result` or while no batch was open (a store of schema 7's words too); a
    /// relayed one did.
    #[test]
    fn relayed_nothing_names_every_note_that_relayed_nothing() {
        use crate::domain::answers::{NO_BATCH_IS_OPEN, NO_BATCH_IS_OPEN_SCHEMA_7};
        use crate::domain::commands::ITEM_SKIPPED;

        for note in [
            NOT_A_QA_RESULT,
            NO_BATCH_IS_OPEN,
            NO_BATCH_IS_OPEN_SCHEMA_7,
            ITEM_SKIPPED,
            crate::domain::guard::NOTHING_SENT,
        ] {
            assert!(super::relayed_nothing(Some(note)), "{note}");
        }
        assert!(!super::relayed_nothing(Some(&sent_to(&gh17()))));
        assert!(!super::relayed_nothing(None));
    }

    fn now() -> Timestamp {
        at(ASKED)
    }

    fn call(tool: &str, input: Value, cwd: Option<&str>) -> PendingCall {
        PendingCall {
            tool: tool.to_owned(),
            input,
            cwd: cwd.map(str::to_owned),
        }
    }

    fn install() -> PendingCall {
        call(
            "Bash",
            json!({"command": "npm install --save-exact left-pad",
                "description": "Install the package"}),
            Some("/repos/acme-demo/.claude/worktrees/gh-17"),
        )
    }

    const WORKTREE: &str = "/repos/acme-demo/.claude/worktrees/gh-17";

    /// The `permission` Question of `call`, as the poll asks it: in the call's folder, else
    /// the worktree, with the call's own reason.
    fn asked(call: &PendingCall) -> Question {
        permission_question(
            (&item_id("acme-demo-17"), &gh17(), Some("fake-17")),
            &from_transcript(call),
            (call.cwd.as_deref().unwrap_or(WORKTREE), Path::new(WORKTREE)),
            reason_of(&call.input),
            false,
            &now(),
        )
    }

    fn command(question: &Question) -> &str {
        let Question::Permission { command, .. } = question else {
            panic!("a permission Question");
        };
        command
    }

    #[test]
    fn the_permission_question_takes_the_command_the_reason_the_rule_and_always() {
        assert_eq!(
            serde_json::to_value(asked(&install())).unwrap(),
            json!({
                "kind": "permission", "item": "acme-demo-17", "agent": "gh-17",
                "agentId": "fake-17", "tool": "Bash",
                "command": "npm install --save-exact left-pad",
                "cwd": "/repos/acme-demo/.claude/worktrees/gh-17",
                "reason": "Install the package", "addDir": null,
                "rule": "Bash(npm install --save-exact left-pad)",
                "always": "npm install --save-exact left-pad",
                "askedAt": ASKED
            })
        );
        let Question::Permission { reason, .. } =
            asked(&call("Bash", json!({"command": "make"}), None))
        else {
            panic!("a permission Question");
        };
        assert_eq!(reason, None);
    }

    /// Ruling R11: a call other than Bash shows its bare target, its kind in `tool`.
    #[test]
    fn a_non_bash_command_is_its_bare_target() {
        let write = asked(&call(
            "Write",
            json!({"file_path": format!("{WORKTREE}/new.txt"), "content": "a".repeat(300)}),
            None,
        ));
        assert_eq!(command(&write), format!("{WORKTREE}/new.txt"));
        let fetch = asked(&call(
            "WebFetch",
            json!({"url": "https://example.com/a"}),
            None,
        ));
        assert_eq!(command(&fetch), "https://example.com/a");
        let search = asked(&call("WebSearch", json!({"query": "x"}), None));
        assert_eq!(command(&search), "");
        let long = asked(&call(
            "NotebookEdit",
            json!({"content": "é".repeat(300)}),
            None,
        ));
        assert_eq!(command(&long).chars().count(), 200, "characters, not bytes");
        let no_command = asked(&call("Bash", json!({"timeout": 5}), None));
        assert_eq!(command(&no_command), r#"{"timeout":5}"#);
    }

    /// The same call held again after an Allow asks with no rule and no Always: its Allow
    /// runs the agent in Safe auto until its next step (D12, F10).
    #[test]
    fn a_call_held_again_asks_with_no_rule_and_no_always() {
        let again = permission_question(
            (&item_id("acme-demo-17"), &gh17(), None),
            &from_transcript(&install()),
            (WORKTREE, Path::new(WORKTREE)),
            Some("Install the package".to_owned()),
            true,
            &now(),
        );
        let Question::Permission {
            rule,
            always,
            reason,
            command,
            ..
        } = again
        else {
            panic!("a permission Question");
        };
        assert_eq!((rule, always), (None, None));
        assert_eq!(reason.as_deref(), Some(super::HELD_AGAIN));
        assert_eq!(command, "npm install --save-exact left-pad");
    }

    #[test]
    fn on_approval_moved_on_another_call_and_relay() {
        let held = asked(&install());
        let waits = Turn::WaitsOnUser(Some(WaitingFor::InputNeeded));
        let install = from_transcript(&install());
        let on = |turn: &Turn, call: Option<&HeldCall>, decision| {
            on_approval(&held, turn, call, decision, Path::new(WORKTREE))
        };
        assert_eq!(
            on(&Turn::Working, Some(&install), Decision::Allow),
            Approval::MovedOn,
            "mid-turn: the user answered in the terminal"
        );
        assert_eq!(
            on(&Turn::Ended, Some(&install), Decision::Allow),
            Approval::MovedOn
        );
        assert_eq!(on(&waits, None, Decision::Allow), Approval::MovedOn);
        let other = from_transcript(&call("Bash", json!({"command": "rm -rf build"}), None));
        assert_eq!(
            on(&waits, Some(&other), Decision::Allow),
            Approval::AnotherCall
        );
        assert_eq!(
            on(&waits, Some(&install), Decision::Allow),
            Approval::Relay {
                command: "npm install --save-exact left-pad".to_owned(),
                grant: Some(Grant::Rules(vec![
                    "Bash(npm install --save-exact left-pad)".to_owned()
                ])),
            }
        );
        assert_eq!(
            on(&waits, Some(&install), Decision::Deny),
            Approval::Relay {
                command: "npm install --save-exact left-pad".to_owned(),
                grant: None,
            }
        );
        let elsewhere = from_transcript(&call(
            "Bash",
            json!({"command": "npm install --save-exact left-pad"}),
            None,
        ));
        assert!(
            same_call(&held, &elsewhere),
            "the same tool and command is the same call, whatever its cwd or description"
        );
        assert!(!same_call(&question(Some("acme-demo-17")), &install));
    }

    /// F8: the transcript's Edit and the job state's `Update` name one call.
    #[test]
    fn a_call_from_needs_is_the_same_call_as_the_transcripts() {
        let path = format!("{WORKTREE}/README.md");
        let edit = asked(&call(
            "Edit",
            json!({"file_path": path, "old_string": "a", "new_string": "b"}),
            None,
        ));
        let needs = from_needs(&format!("approve Update: {path}")).unwrap();
        assert!(same_call(&edit, &needs));
        let waits = Turn::WaitsOnUser(Some(WaitingFor::PermissionPrompt));
        assert_eq!(
            on_approval(
                &edit,
                &waits,
                Some(&needs),
                Decision::Allow,
                Path::new(WORKTREE)
            ),
            Approval::Relay {
                command: path.clone(),
                grant: Some(Grant::Rules(vec!["Edit(README.md)".to_owned()])),
            }
        );
    }

    /// The asked Question decides (D12): a card with no rule relays Safe auto, whatever the
    /// call's rules are now; a glob's card has none.
    #[test]
    fn an_allow_of_a_card_with_no_rule_relays_safe_auto() {
        let glob = call("Bash", json!({"command": "rm -f build/*.tmp"}), None);
        let asked_glob = asked(&glob);
        assert!(matches!(
            asked_glob,
            Question::Permission {
                rule: None,
                always: None,
                ..
            }
        ));
        let waits = Turn::WaitsOnUser(Some(WaitingFor::PermissionPrompt));
        let on = |question: &Question, call: &PendingCall| {
            on_approval(
                question,
                &waits,
                Some(&from_transcript(call)),
                Decision::Allow,
                Path::new(WORKTREE),
            )
        };
        assert_eq!(
            on(&asked_glob, &glob),
            Approval::Relay {
                command: "rm -f build/*.tmp".to_owned(),
                grant: Some(Grant::SafeAuto),
            }
        );
        let again = permission_question(
            (&item_id("acme-demo-17"), &gh17(), None),
            &from_transcript(&install()),
            (WORKTREE, Path::new(WORKTREE)),
            None,
            true,
            &now(),
        );
        assert_eq!(
            on(&again, &install()),
            Approval::Relay {
                command: "npm install --save-exact left-pad".to_owned(),
                grant: Some(Grant::SafeAuto),
            }
        );
    }

    #[test]
    fn relay_argv_is_the_copy_argv_then_allowed_tools_and_a_double_dash() {
        let rule = "Bash(npm install --save-exact left-pad)";
        let rules = Grant::Rules(vec![rule.to_owned()]);
        let argv = relay_argv(
            "sess-1",
            &gh17(),
            Some(cell("c2/high")),
            CliAgent::Claude,
            &lock(),
            &auto(),
            &rules,
        )
        .unwrap();
        let settings = CliAgent::Claude.session_settings(
            Some(cell("c2/high")),
            &lock(),
            &[],
            &[],
            AgentHooks::Off,
        );
        assert_eq!(
            argv,
            [
                "claude",
                "--bg",
                "--resume",
                "sess-1",
                "--name",
                "gh-17",
                "--model",
                "sonnet",
                "--effort",
                "high",
                "--settings",
                &settings,
                "--permission-mode",
                "auto",
                "--allowedTools",
                rule,
                "--",
            ]
        );
        let copy =
            resume_argv("sess-1", &gh17(), None, CliAgent::Claude, &lock(), &auto()).unwrap();
        let untiered = relay_argv(
            "sess-1",
            &gh17(),
            None,
            CliAgent::Claude,
            &lock(),
            &auto(),
            &rules,
        )
        .unwrap();
        assert_eq!(untiered[..copy.len()], copy[..]);
        assert_eq!(
            relay_argv(
                "-sess",
                &gh17(),
                None,
                CliAgent::Claude,
                &lock(),
                &auto(),
                &rules
            ),
            None
        );
    }

    /// F10: `--allowedTools` takes many values; `--` ends them.
    #[test]
    fn relay_argv_passes_a_rule_per_part_then_a_double_dash() {
        let rules = Grant::Rules(vec![
            r#"Bash(node -e "console.log(7)")"#.to_owned(),
            "Bash(cat)".to_owned(),
        ]);
        let argv = relay_argv(
            "sess-1",
            &gh17(),
            None,
            CliAgent::Claude,
            &lock(),
            &auto(),
            &rules,
        )
        .unwrap();
        let tail: Vec<&str> = argv[argv.len() - 4..].iter().map(String::as_str).collect();
        assert_eq!(
            tail,
            [
                "--allowedTools",
                r#"Bash(node -e "console.log(7)")"#,
                "Bash(cat)",
                "--"
            ]
        );
    }

    /// D12: an Allow with no rule resumes the copy in Safe auto, with the repository's allow
    /// rules, one `--permission-mode` and no `--allowedTools`.
    #[test]
    fn a_glob_write_has_no_rule_and_allow_resumes_in_auto() {
        use crate::domain::repo_setup::PermissionMode;
        let ask = SessionPermissions {
            mode: PermissionMode::Ask,
            rules: vec!["Bash(npm test)".to_owned()],
            deny: Vec::new(),
            hooks: crate::domain::cli_agent::AgentHooks::Off,
        };
        let argv = relay_argv(
            "sess-1",
            &gh17(),
            None,
            CliAgent::Claude,
            &lock(),
            &ask,
            &Grant::SafeAuto,
        )
        .unwrap();
        let in_auto = SessionPermissions {
            mode: PermissionMode::SafeAuto,
            ..ask.clone()
        };
        assert_eq!(
            Some(argv.clone()),
            resume_argv("sess-1", &gh17(), None, CliAgent::Claude, &lock(), &in_auto)
        );
        assert_eq!(
            argv.iter()
                .filter(|arg| *arg == "--permission-mode")
                .count(),
            1
        );
        let mode = argv
            .iter()
            .position(|arg| arg == "--permission-mode")
            .unwrap();
        assert_eq!(argv[mode + 1], "auto");
        assert!(!argv.iter().any(|arg| arg == "--allowedTools"));
        assert_ne!(
            Some(argv),
            resume_argv("sess-1", &gh17(), None, CliAgent::Claude, &lock(), &ask),
            "the repository's Ask is not this copy's mode"
        );
    }

    #[test]
    fn the_relay_texts_are_the_contracts_sentences() {
        let name = gh17();
        let install = "npm install --save-exact left-pad";
        let cases = [
            (allowed_note(&name), "allowed, gh-17 resumed"),
            (denied_note(&name), "denied, gh-17 resumed"),
            (no_longer_waits(&name), "gh-17 no longer waits"),
            (
                now_waits_on_another_call(&name),
                "gh-17 now waits on another call",
            ),
            (sent_to(&name), "sent to gh-17"),
            (resumed(&name), "resumed gh-17"),
            (
                new_agent(&name, "gh-17-export"),
                "new agent gh-17 on gh-17-export",
            ),
            (waits_for_turn(&name), "waits for gh-17's turn to end"),
            (
                super::HELD_AGAIN.to_owned(),
                "The agent waits on the same call again after your Allow: the rule did not clear \
                 it. Allow lets this agent run in safe auto until its next step.",
            ),
            (
                super::unread_reason(&name),
                "gh-17 waits on a call Jarvis cannot read. Allow lets this agent run in safe auto \
                 until its next step.",
            ),
            (
                approved_text(install),
                "The user approved on the HUD exactly this call: npm install --save-exact \
                 left-pad. Run it now, then continue your task.",
            ),
            (
                denied_text(install),
                "The user denied npm install --save-exact left-pad on the HUD. Continue \
                 without it, or end with `BLOCKED: <reason>`.",
            ),
            (
                qa_none_text("the change has no visible part"),
                "qa: none, the change has no visible part",
            ),
            (NO_WORKER_NO_BRANCH.to_owned(), "no worker and no branch"),
            (NOT_A_QA_RESULT.to_owned(), "not a QA result"),
            (WAITS_FOR_QA_PLAN.to_owned(), "waits for the QA plan"),
            (WAITS_FOR_YOUR_QA.to_owned(), "waits for your QA"),
        ];
        for (text, expected) in cases {
            assert_eq!(text, expected);
        }
    }

    /// Issue #86: the HUD reads where a queued message waits by these lines, from the shared
    /// `fixtures/hud-lines.json`.
    #[test]
    fn the_message_wait_lines_are_the_hud_s() {
        let lines: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/hud-lines.json")).unwrap();
        let name = WorkerName::new("gh-15").unwrap();
        let turn = format!(
            "{}gh-15{}",
            lines["waitsForTurnLead"].as_str().unwrap(),
            lines["turnToEnd"].as_str().unwrap()
        );
        assert_eq!(super::waits_for_turn(&name), turn);
        assert_eq!(lines["messageWaitsForTheGate"], super::WAITS_FOR_THE_GATE);
        assert_eq!(lines["messageWaitsForABranch"], super::BRANCH_WAIT);
        assert_eq!(lines["waitsForTheQaPlan"], super::WAITS_FOR_QA_PLAN);
    }

    #[test]
    fn queue_text_leads_then_quotes_each_doc_in_order_with_its_paths() {
        let docs = [
            Words::Answer {
                question: "Which schema?".to_owned(),
                answer: "The \"new\" one".to_owned(),
                staged: vec![PathBuf::from("/s/a1/x.png"), PathBuf::from("/s/a1/y.txt")],
            },
            Words::Message {
                text: "Also keep the old export.".to_owned(),
                staged: Vec::new(),
            },
        ];
        assert_eq!(
            queue_text("qa: pass\nQA1 PASS", &docs),
            "qa: pass\nQA1 PASS\n\n\
             The user answered your question \"Which schema?\" on the HUD: \"The \"new\" one\" \
             Attached: /s/a1/x.png, /s/a1/y.txt\n\n\
             The user wrote on the HUD: \"Also keep the old export.\""
        );
        assert_eq!(
            queue_text("", &docs[1..]),
            "The user wrote on the HUD: \"Also keep the old export.\"",
            "no lead: no blank line first"
        );
        assert_eq!(queue_text("qa: pass", &[]), "qa: pass");
    }

    fn worker_question(item: &str) -> Question {
        serde_json::from_value(json!({
            "kind": "text", "item": item, "question": "Which schema?",
            "recommended": "the new one", "evidence": "asked by worker gh-17",
            "options": [], "draft": null, "askedAt": ASKED
        }))
        .unwrap()
    }

    fn doc(value: Value) -> InboxDoc {
        serde_json::from_value(value).unwrap()
    }

    fn done_at(at: &str, done: bool) -> Value {
        if done { json!(at) } else { Value::Null }
    }

    fn answer(question: &str, asked_at: &str, at: &str, clarify: bool, done: bool) -> InboxDoc {
        doc(json!({
            "kind": "answer", "question": question, "questionAskedAt": asked_at,
            "answer": "the new one", "clarify": clarify, "attachments": [], "at": at,
            "doneAt": done_at(at, done), "note": null
        }))
    }

    fn message(item: &str, at: &str, done: bool) -> InboxDoc {
        doc(json!({
            "kind": "message", "item": item, "text": "Keep the old export.",
            "attachments": [], "at": at, "doneAt": done_at(at, done), "note": null
        }))
    }

    #[test]
    fn queued_takes_only_this_items_untaken_worker_answers_and_messages() {
        let at = |minute: u32| format!("2026-11-05T10:{minute:02}:00Z");
        let hud = state(
            vec![
                ("acme-demo-17", item("acme/demo", 17, "todo")),
                ("acme-demo-18", item("acme/demo", 18, "todo")),
            ],
            vec![
                ("acme-demo-17-2", worker_question("acme-demo-17")),
                ("acme-demo-17-1", question(Some("acme-demo-17"))),
                ("acme-demo-18-1", worker_question("acme-demo-18")),
            ],
        );
        let rating_asked = "2026-10-28T09:30:00Z";
        let inbox: BTreeMap<InboxId, InboxDoc> = [
            (
                "a-late",
                answer("acme-demo-17-2", ASKED, &at(5), false, false),
            ),
            ("m-early", message("acme-demo-17", &at(1), false)),
            (
                "a-taken",
                answer("acme-demo-17-2", ASKED, &at(0), false, true),
            ),
            (
                "a-clarify",
                answer("acme-demo-17-2", ASKED, &at(2), true, false),
            ),
            (
                "a-old-ask",
                answer(
                    "acme-demo-17-2",
                    "2026-11-05T08:00:00Z",
                    &at(3),
                    false,
                    false,
                ),
            ),
            (
                "a-rating",
                answer("acme-demo-17-1", rating_asked, &at(4), false, false),
            ),
            (
                "a-other",
                answer("acme-demo-18-1", ASKED, &at(0), false, false),
            ),
            ("m-other", message("acme-demo-18", &at(0), false)),
            ("m-taken", message("acme-demo-17", &at(0), true)),
        ]
        .into_iter()
        .map(|(id, doc)| (InboxId::new(id).unwrap(), doc))
        .collect();
        let docs = queued(&hud, &inbox, &item_id("acme-demo-17"));
        let ids: Vec<&str> = docs.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["m-early", "a-late"]);
        let words: Vec<Words> = docs
            .iter()
            .filter_map(|(_, doc)| words_of(doc, &hud))
            .collect();
        assert_eq!(
            words,
            [
                Words::Message {
                    text: "Keep the old export.".to_owned(),
                    staged: Vec::new()
                },
                Words::Answer {
                    question: "Which schema?".to_owned(),
                    answer: "the new one".to_owned(),
                    staged: Vec::new()
                },
            ]
        );
        let gone = answer("acme-demo-9-1", ASKED, ASKED, false, false);
        assert_eq!(
            words_of(&gone, &hud),
            None,
            "a Question the state no longer holds"
        );
    }

    #[test]
    fn a_workers_question_is_a_text_question_asked_by_a_worker() {
        assert!(is_workers_question(&worker_question("acme-demo-17")));
        assert!(!is_workers_question(&question(Some("acme-demo-17"))));
        let mut not_a_name = worker_question("acme-demo-17");
        if let Question::Text { evidence, .. } = &mut not_a_name {
            "asked by worker -x".clone_into(evidence);
        }
        assert!(!is_workers_question(&not_a_name));
    }

    /// Issue #62: a Worker's yes or no is a `choice` asked by the Worker: its answer, "Yes" or the
    /// user's own text, is queued for the Worker and quoted as a text answer's words are.
    #[test]
    fn a_workers_choice_is_its_question_and_its_answer_is_quoted_as_the_users_words() {
        let yes_no: Question = serde_json::from_value(json!({
            "kind": "choice", "item": "acme-demo-17", "question": "Add the index?",
            "recommended": "Yes", "evidence": "asked by worker gh-17", "options": ["Yes", "No"],
            "draft": null, "askedAt": ASKED
        }))
        .unwrap();
        assert!(is_workers_question(&yes_no));
        let hud = state(
            vec![("acme-demo-17", item("acme/demo", 17, "todo"))],
            vec![("acme-demo-17-1", yes_no)],
        );
        let mut yes = answer(
            "acme-demo-17-1",
            ASKED,
            "2026-11-05T10:00:00Z",
            false,
            false,
        );
        if let InboxDoc::Answer { answer, .. } = &mut yes {
            "Yes".clone_into(answer);
        }
        let inbox = BTreeMap::from([(InboxId::new("a-yes").unwrap(), yes)]);
        let docs = queued(&hud, &inbox, &item_id("acme-demo-17"));
        let words: Vec<Words> = docs
            .iter()
            .filter_map(|(_, doc)| words_of(doc, &hud))
            .collect();
        assert_eq!(
            queue_text("", &words),
            "The user answered your question \"Add the index?\" on the HUD: \"Yes\""
        );
    }

    #[test]
    fn qa_lines_parse_pass_and_fail_and_refuse_anything_else() {
        assert_eq!(
            qa_lines("QA1 PASS\n\n  QA2 FAIL: the \"Export\" button says qa: none  \nQA10 PASS"),
            Ok(vec![
                QaLine::Pass("QA1".to_owned(), None),
                QaLine::Fail(
                    "QA2".to_owned(),
                    "the \"Export\" button says qa: none".to_owned()
                ),
                QaLine::Pass("QA10".to_owned(), None),
            ])
        );
        for refused in [
            "",
            "  \n ",
            "looks good",
            "QA1 PASS\nlooks good",
            "QA PASS",
            "QAx PASS",
            "QA1 pass",
            "QA1 FAIL",
            "QA1 FAIL:   ",
            "QA1 NOT TESTABLE",
            "QA1 NOT TESTABLE:  ",
            "QA1 not testable: no browser",
            "qa1 PASS",
        ] {
            assert_eq!(qa_lines(refused), Err(NOT_A_QA_RESULT), "{refused:?}");
        }
    }

    /// The HUD's real output for a FAIL note typed over two lines: `qaAnswer` in
    /// `ui/src/model/questionCard.ts` keeps the note's line break, pinned by its own test ("keeps a
    /// line break inside a FAIL note") on this exact string.
    const HUD_FAIL_OVER_TWO_LINES: &str =
        "QA1 PASS\nQA2 FAIL: the \"Export\" button\nsays qa: none";

    #[test]
    fn a_fail_note_s_continuation_lines_are_part_of_its_note() {
        assert_eq!(
            qa_lines(HUD_FAIL_OVER_TWO_LINES),
            Ok(vec![
                QaLine::Pass("QA1".to_owned(), None),
                QaLine::Fail(
                    "QA2".to_owned(),
                    "the \"Export\" button\nsays qa: none".to_owned()
                ),
            ])
        );
        assert_eq!(
            qa_answer_text(&qa_lines(HUD_FAIL_OVER_TWO_LINES).unwrap()),
            format!("qa:\n{HUD_FAIL_OVER_TWO_LINES}"),
            "relayed as the HUD wrote it"
        );
        for refused in ["looks good\nQA1 PASS", "QA1 PASS\nlooks good"] {
            assert_eq!(qa_lines(refused), Err(NOT_A_QA_RESULT), "{refused:?}");
        }
    }

    #[test]
    fn qa_answer_text_leads_with_pass_only_when_no_line_fails() {
        let pass = [
            QaLine::Pass("QA1".to_owned(), None),
            QaLine::Pass("QA2".to_owned(), None),
        ];
        assert_eq!(qa_answer_text(&pass), "qa: pass\nQA1 PASS\nQA2 PASS");
        let fail = [
            QaLine::Pass("QA1".to_owned(), None),
            QaLine::Fail("QA2".to_owned(), "no \"Export\" button".to_owned()),
        ];
        assert_eq!(
            qa_answer_text(&fail),
            "qa:\nQA1 PASS\nQA2 FAIL: no \"Export\" button"
        );
    }

    /// Issue #82: a PASS may carry the tester's note, and a test the tester could not run is
    /// `NOT TESTABLE: <reason>`; each note may go on over the next lines.
    #[test]
    fn qa_lines_read_a_pass_note_and_a_not_testable_reason() {
        assert_eq!(
            qa_lines(
                "QA1 PASS: only on Chrome\nnot on Safari\nQA2 NOT TESTABLE: needs a second account\nQA3 PASS"
            ),
            Ok(vec![
                QaLine::Pass(
                    "QA1".to_owned(),
                    Some("only on Chrome\nnot on Safari".to_owned())
                ),
                QaLine::NotTestable("QA2".to_owned(), "needs a second account".to_owned()),
                QaLine::Pass("QA3".to_owned(), None),
            ])
        );
        assert_eq!(
            qa_lines("QA1 PASS:   "),
            Ok(vec![QaLine::Pass("QA1".to_owned(), None)]),
            "a blank PASS note is no note"
        );
    }

    /// Issue #82: a NOT TESTABLE line is no FAIL, so the Worker's relay leads `qa: pass` and
    /// carries every line, the notes and the reasons with them.
    #[test]
    fn a_not_testable_line_is_relayed_with_the_passes() {
        let lines = [
            QaLine::Pass("QA1".to_owned(), Some("slow on a phone".to_owned())),
            QaLine::NotTestable("QA2".to_owned(), "unit tests only".to_owned()),
        ];
        assert_eq!(
            qa_answer_text(&lines),
            "qa: pass\nQA1 PASS: slow on a phone\nQA2 NOT TESTABLE: unit tests only"
        );
    }
}
