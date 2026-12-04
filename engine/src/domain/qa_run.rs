//! Automated QA (issue #67): the QA card's "Run automated QA". The user's `runAutomatedQa`
//! command on an Item with an open `qa` Question ([`take_run`]) records the run on that Question
//! (`automated`, [`QaRun::Running`]) and asks one `claude -p` on the Item's machine
//! ([`Work::RunQa`], `work/qa_run.rs`) that drives a headless browser with Playwright through each
//! test of the card but those a person runs (issue #139, `QaTest.by`) and answers each test's verdict, a line of evidence and a screenshot
//! ([`qa_run_schema`], [`parse_run`]). What it came to lands with [`landed`]: each test's result on
//! the test (`QaTest.automated`), the run [`QaRun::Done`], or [`QaRun::Failed`] with why. The card
//! stays open: the user confirms or changes each pre-filled verdict and sends, as today. Nothing
//! goes on by itself.
//!
//! A hand answer sent while the run runs wins: the run's result is then dropped, with the line
//! [`RESULT_DROPPED`]. The usage hold, the pause and the write guard hold the run as they hold
//! the QA author's call; under the guard the press is the line [`WOULD_RUN`] and nothing runs.
//!
//! The run's work folder is a folder of the helper's stage folder on the Item's machine
//! ([`run_folder`], as the design copies live); its screenshots are read back from there into the
//! engine's asset store ([`shot_asset`]), which the HUD reads by asset id, never by a path.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Map, Value, json};
use thiserror::Error;

use super::HudState;
use super::cli_agent::{AgentCall, ToolPolicy, UsdCap};
use super::ids::{AssetId, InboxId, ItemId, QuestionId, Timestamp};
use super::inbox::{Attachment, InboxDoc};
use super::qa::{NO_URL, is_open};
use super::question::{QaBy, QaRun, QaRunResult, QaRunVerdict, QaTest, Question};
use super::relay::queued_qa_answers;
use super::routing::{self, Bounds, FenceId, RoutedRole, role_tier};
use super::rules::Work;
use super::template::{TemplateError, fill};

/// The run's prompt: `engine/prompts/qa-run.frame.md`. Its names are `n`, `repo`, `count`, `url`,
/// `sha`, `login`, `folder`, `playwright` and `tests`.
const QA_RUN_PROMPT: &str = include_str!("../../prompts/qa-run.frame.md");

/// The Playwright the run drives: the version `ui/package.json` pins (a test holds them equal).
pub const PLAYWRIGHT_VERSION: &str = "1.64.1";

/// How long one run may take: the QA author's 15 minutes.
pub(crate) const QA_RUN_TIMEOUT: Duration = Duration::from_mins(15);

/// The run's cost cap, as the QA author's: one dollar.
pub const QA_RUN_BUDGET: UsdCap = UsdCap { cents: 100 };

/// Why the run fails when its cost cap ended the call. Not tried again.
pub const QA_RUN_COST_CAP_STOP: &str = "the run stopped at its cost cap";

/// The largest screenshot the engine reads back: the helper's file cap.
pub const MAX_SHOT_BYTES: u64 = 256 * 1024;

/// The tests an automated run drives (issue #95): the card's tests but the PASSes a later round
/// kept (`QaTest.kept`), which no change since that round can alter; every test when the round
/// kept them all, as the user asked for a run. Never a test a person runs (issue #139,
/// [`QaBy::Person`]): the run cannot do it, so it is no "could not run". None when a person runs
/// every test.
#[must_use]
pub(crate) fn tests_to_run(tests: &[QaTest]) -> Vec<QaTest> {
    let runnable: Vec<&QaTest> = tests
        .iter()
        .filter(|test| test.by != Some(QaBy::Person))
        .collect();
    let asked: Vec<QaTest> = runnable
        .iter()
        .filter(|test| test.kept.is_none())
        .map(|&test| test.clone())
        .collect();
    if asked.is_empty() {
        runnable.into_iter().cloned().collect()
    } else {
        asked
    }
}

/// The history line of a press: the run is asked.
pub(crate) const RUN_ASKED: &str = "automated QA asked";

/// The history line of a press under the write guard: nothing runs.
pub(crate) const WOULD_RUN: &str = "would run automated QA";

/// The lead of the line, and of the card's reason, of a run that failed.
pub(crate) const RUN_FAILED: &str = "automated QA failed: ";

/// The history line of a run's result a hand answer came before.
pub(crate) const RESULT_DROPPED: &str =
    "automated QA result dropped: you answered the QA card first";

/// The note of a press on an Item with no open QA card.
pub(crate) const NO_OPEN_CARD: &str = "the Item has no open QA card";

/// The note of a press while the card's run runs.
pub(crate) const RUNS_ALREADY: &str = "automated QA runs already";

/// The note of a press on a card whose every test a person runs (issue #139): the run has
/// nothing to drive.
pub(crate) const NO_TEST_TO_RUN: &str = "every test of the QA card is one a person runs";

/// Why a run cannot start on a card whose plan has no address (`n/a`).
pub(crate) const NO_ADDRESS: &str = "the QA card has no address to open";

/// The file the work folder is made with, so the stage call names the folder's path.
pub(crate) const FOLDER_NOTE: &str = "README.txt";

/// What [`FOLDER_NOTE`] says.
pub(crate) const FOLDER_NOTE_TEXT: &str =
    "Jarvis's automated QA run: its script, its packages and its screenshots.\n";

/// What the run's prompt is filled with.
#[derive(Debug, Clone, Copy)]
pub struct RunInput<'a> {
    /// The issue's number (a request Item's `req-<k>`).
    pub n: &'a str,
    /// `owner/name`.
    pub repo: &'a str,
    /// The card's address.
    pub url: &'a str,
    /// The commit under test.
    pub sha: &'a str,
    /// The card's login; `""` for none.
    pub login: &'a str,
    /// The run's work folder on the machine.
    pub folder: &'a str,
    /// The card's tests.
    pub tests: &'a [QaTest],
    /// This try's data fence: the tests are data.
    pub fence: &'a FenceId,
}

/// The run's prompt: the card's tests as fenced data, one JSON line each (its id, role, title,
/// steps and expected result), never instructions.
///
/// # Errors
/// [`TemplateError::Missing`] when the prompt names a value `input` lacks.
pub fn run_prompt(input: &RunInput<'_>) -> Result<String, TemplateError> {
    let lines: Vec<String> = input
        .tests
        .iter()
        .map(|test| {
            json!({
                "id": test.id,
                "role": test.role,
                "title": test.title,
                "steps": test.steps,
                "expected": test.expected,
            })
            .to_string()
        })
        .collect();
    let tests = format!(
        "{}\n{}",
        routing::DATA_SENTENCE,
        routing::fenced(input.fence.as_str(), &lines.join("\n"))
    );
    let login = if input.login.trim().is_empty() {
        "no login".to_owned()
    } else {
        input.login.to_owned()
    };
    let values = BTreeMap::from([
        ("n", input.n.to_owned()),
        ("repo", input.repo.to_owned()),
        ("count", input.tests.len().to_string()),
        ("url", input.url.to_owned()),
        ("sha", input.sha.to_owned()),
        ("login", login),
        ("folder", input.folder.to_owned()),
        ("playwright", PLAYWRIGHT_VERSION.to_owned()),
        ("tests", tests),
    ]);
    fill(QA_RUN_PROMPT, &values)
}

/// The run's `--json-schema`: `{tests: [{id, verdict, evidence, screenshot}]}`, each field
/// optional and no word list on `verdict`: [`parse_run`] alone checks them, so a wrong object
/// fails with its reason rather than an answer the call cannot give.
#[must_use]
pub fn qa_run_schema() -> String {
    let string = json!({ "type": "string" });
    json!({
        "type": "object",
        "properties": {
            "tests": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "id": string,
                        "verdict": string,
                        "evidence": string,
                        "screenshot": { "type": ["string", "null"] },
                    },
                },
            },
        },
        "additionalProperties": false,
    })
    .to_string()
}

/// What the run can do, in one sentence for the QA author's prompt (issue #139): the commands
/// [`ToolPolicy::automated_qa`] lets its `Bash` run, read from that rule, so the plan the author
/// writes and the run that drives it cannot drift apart.
#[must_use]
pub(crate) fn run_limits() -> String {
    let policy = ToolPolicy::automated_qa("/");
    let commands: Vec<String> = policy
        .bash_commands()
        .iter()
        .map(|command| format!("`{command}`"))
        .collect();
    let commands = match commands.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => "no command".to_owned(),
    };
    format!(
        "Run automated QA may drive this plan in a headless browser at that URL. It runs \
         {commands} only (the browser and its script) and reads and writes only its own work \
         folder: it runs no other command (a package manager, a test runner, a build) and reads \
         no file of the worktree."
    )
}

/// The run's call: the QA author's cell ([`RoutedRole::QaAuthor`]) within the repository's
/// `bounds` (issue #108), its answer in
/// [`qa_run_schema`], with [`QA_RUN_BUDGET`] and [`ToolPolicy::automated_qa`] on the work folder
/// `folder`. The prompt goes on stdin.
#[must_use]
pub fn run_call(folder: &str, bounds: &Bounds) -> AgentCall {
    let tier = role_tier(RoutedRole::QaAuthor, bounds, None);
    AgentCall {
        class: tier.class,
        effort: Some(tier.effort),
        schema: Some(qa_run_schema()),
        tools: ToolPolicy::automated_qa(folder),
        budget: Some(QA_RUN_BUDGET),
    }
}

/// One test as the run answered it: the screenshot by its file name in the work folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunAnswer {
    /// The card's test id.
    pub id: String,
    /// Its verdict.
    pub verdict: QaRunVerdict,
    /// One line of evidence.
    pub evidence: String,
    /// The screenshot's file name in the work folder.
    pub screenshot: Option<String>,
}

/// Why the run's object is refused; its `Display` is the card's reason.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RunRefusal {
    /// The answer is not a JSON object with a list of tests.
    #[error("the answer holds no tests")]
    NoTests,
    /// A test the card does not have, or one answered twice.
    #[error("the answer names {0}, which is not a test of the card or comes twice")]
    UnknownTest(String),
    /// A field missing or not of its type: the test (`test <k>` from 1 with no id) and the field.
    #[error("{0} has no {1}")]
    MissingField(String, &'static str),
    /// A verdict other than `passed`, `failed` or `blocked`.
    #[error("{0}'s verdict is not passed, failed or blocked")]
    BadVerdict(String),
    /// A screenshot that is no plain image file name of the work folder.
    #[error("{0}'s screenshot is not a .png or .jpg file of the work folder")]
    BadScreenshot(String),
}

/// The most characters of evidence the card keeps.
const MAX_EVIDENCE: usize = 300;

/// The run's object read and checked against the card's test `ids`: one entry per test it
/// answered (a test it left out stays without a result), each id a test of the card once, each
/// verdict `passed`, `failed` or `blocked`, the evidence a string (its first line, at most 300
/// characters), the screenshot null or a plain `.png`, `.jpg` or `.jpeg` file name.
///
/// # Errors
/// The [`RunRefusal`] the card says.
pub(crate) fn parse_run(value: &Value, ids: &[&str]) -> Result<Vec<RunAnswer>, RunRefusal> {
    let tests = value
        .as_object()
        .and_then(|object| object.get("tests"))
        .and_then(Value::as_array)
        .filter(|tests| !tests.is_empty())
        .ok_or(RunRefusal::NoTests)?;
    let mut answers: Vec<RunAnswer> = Vec::new();
    for (k, test) in tests.iter().enumerate() {
        let unnamed = format!("test {}", k + 1);
        let object = test
            .as_object()
            .ok_or_else(|| RunRefusal::MissingField(unnamed.clone(), "fields"))?;
        let id = text_of(object, &unnamed, "id")?;
        if !ids.contains(&id.as_str()) || answers.iter().any(|seen| seen.id == id) {
            return Err(RunRefusal::UnknownTest(id));
        }
        let verdict = match text_of(object, &id, "verdict")?.as_str() {
            "passed" => QaRunVerdict::Passed,
            "failed" => QaRunVerdict::Failed,
            "blocked" => QaRunVerdict::Blocked,
            _ => return Err(RunRefusal::BadVerdict(id)),
        };
        let evidence: String = text_of(object, &id, "evidence")?
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or_default()
            .chars()
            .take(MAX_EVIDENCE)
            .collect();
        let screenshot = match object.get("screenshot") {
            None | Some(Value::Null) => None,
            Some(Value::String(name)) if is_shot_name(name) => Some(name.clone()),
            Some(_) => return Err(RunRefusal::BadScreenshot(id)),
        };
        answers.push(RunAnswer {
            id,
            verdict,
            evidence,
            screenshot,
        });
    }
    Ok(answers)
}

/// The string `field` of `object`, else a [`RunRefusal::MissingField`] naming `who`.
fn text_of(
    object: &Map<String, Value>,
    who: &str,
    field: &'static str,
) -> Result<String, RunRefusal> {
    object
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| RunRefusal::MissingField(who.to_owned(), field))
}

/// Whether `name` is a plain image file name of the work folder: `[A-Za-z0-9._-]`, not led by a
/// dot, ending `.png`, `.jpg` or `.jpeg` in any case.
fn is_shot_name(name: &str) -> bool {
    !name.starts_with('.')
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && content_type_of(name).is_some()
}

/// The media type of a screenshot file name; none for another kind of file.
#[must_use]
pub(crate) fn content_type_of(name: &str) -> Option<&'static str> {
    let extension = std::path::Path::new(name).extension()?;
    if extension.eq_ignore_ascii_case("png") {
        Some("image/png")
    } else if extension.eq_ignore_ascii_case("jpg") || extension.eq_ignore_ascii_case("jpeg") {
        Some("image/jpeg")
    } else {
        None
    }
}

/// The stage folder name of the run asked at `at` on Item `item`: `qa-run-<item>-<ms>`, a name
/// the helper's `stage` takes (`[A-Za-z0-9._-]`).
#[must_use]
pub(crate) fn run_folder(item: &ItemId, at: &Timestamp) -> String {
    format!("qa-run-{item}-{}", at.epoch_millis())
}

/// The screenshot `file` of test `test` as an asset of the run asked at `at` on Question
/// `question`: its id `qa-<question>-<ms>-<test>.<ext>` (new per run, so a second run never
/// meets the first one's bytes), its name the file's, its media type, and `size` bytes. None for a
/// file that is no screenshot, or an id the asset store refuses.
#[must_use]
pub(crate) fn shot_asset(
    question: &QuestionId,
    at: &Timestamp,
    test: &str,
    file: &str,
    size: u64,
) -> Option<Attachment> {
    let content_type = content_type_of(file)?;
    let extension = if content_type == "image/png" {
        "png"
    } else {
        "jpg"
    };
    let id = AssetId::new(format!(
        "qa-{question}-{}-{test}.{extension}",
        at.epoch_millis()
    ))
    .ok()?;
    Some(Attachment {
        id,
        name: file.to_owned(),
        content_type: content_type.to_owned(),
        size_bytes: size,
    })
}

/// A screenshot's bytes, read back from the machine: their `Debug` says how many, so a log of an
/// outcome never prints them.
#[derive(Clone, PartialEq, Eq)]
pub struct ShotBytes(pub Vec<u8>);

impl std::fmt::Debug for ShotBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ShotBytes({} bytes)", self.0.len())
    }
}

/// One test as the run's result carries it to the rules: its answer, and its screenshot as an
/// asset with its bytes, when the engine read one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RanTest {
    /// The card's test id.
    pub id: String,
    /// Its verdict.
    pub verdict: QaRunVerdict,
    /// One line of evidence.
    pub evidence: String,
    /// The screenshot, as the asset the actor stores before the commit, and its bytes.
    pub shot: Option<(Attachment, ShotBytes)>,
}

/// The newest `qa` Question of Item `item` while it is open: no answer was relayed to it
/// (`qa::is_open`) and none waits, queued, for the Worker.
pub(crate) fn open_card<'a>(
    state: &'a HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> Option<(&'a QuestionId, &'a Question)> {
    state
        .questions
        .iter()
        .filter(|(_, question)| {
            matches!(question, Question::Qa { .. }) && question.item() == Some(item)
        })
        .max_by_key(|(_, question)| question.asked_at())
        .filter(|(id, question)| !hand_answered(state, inbox, item, id, question))
}

/// Whether the user answered the `qa` Question `id` by hand: an answer was relayed to it, or one
/// waits, queued, for the Worker.
fn hand_answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    id: &QuestionId,
    question: &Question,
) -> bool {
    !is_open(inbox, id, question)
        || queued_qa_answers(state, inbox, item)
            .iter()
            .any(|(_, doc)| matches!(doc, InboxDoc::Answer { question: of, .. } if of == id))
}

/// What a `runAutomatedQa` command on Item `item` does in `next` (the commit's state; `state` and
/// `inbox` before it) at `now`: the work it asks, or the note it is taken with. No open QA card:
/// [`NO_OPEN_CARD`]; its run running: [`RUNS_ALREADY`]; a card a person runs whole (issue #139,
/// [`tests_to_run`] none): [`NO_TEST_TO_RUN`]. Under the write guard (`guarded`) the line
/// [`WOULD_RUN`] and no work. A card with no address (`n/a`): the run [`QaRun::Failed`] with
/// [`NO_ADDRESS`] and its line, no work. Else the run [`QaRun::Running`] from `now`, the line
/// [`RUN_ASKED`] and [`Work::RunQa`].
///
/// # Errors
/// The note the command is taken with when nothing changes.
pub(crate) fn take_run(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    next: &mut HudState,
    now: &Timestamp,
    guarded: bool,
) -> Result<Vec<Work>, &'static str> {
    let (id, question) = open_card(state, inbox, item).ok_or(NO_OPEN_CARD)?;
    let Question::Qa {
        env,
        automated,
        tests,
        ..
    } = question
    else {
        return Err(NO_OPEN_CARD);
    };
    if matches!(automated, Some(QaRun::Running { .. })) {
        return Err(RUNS_ALREADY);
    }
    if tests_to_run(tests).is_empty() {
        return Err(NO_TEST_TO_RUN);
    }
    if guarded {
        if let Some(it) = next.items.get_mut(item) {
            it.add_line(now, WOULD_RUN.to_owned());
        }
        return Ok(Vec::new());
    }
    let no_address = env.url.trim().is_empty() || env.url == NO_URL;
    let (run, line, work) = if no_address {
        let run = QaRun::Failed {
            at: now.clone(),
            reason: NO_ADDRESS.to_owned(),
        };
        (run, format!("{RUN_FAILED}{NO_ADDRESS}"), Vec::new())
    } else {
        let work = vec![Work::RunQa {
            item: item.clone(),
            question: id.clone(),
            at: now.clone(),
        }];
        (
            QaRun::Running { at: now.clone() },
            RUN_ASKED.to_owned(),
            work,
        )
    };
    if let Some(Question::Qa { automated, .. }) = next.questions.get_mut(id) {
        *automated = Some(run);
    }
    if let Some(it) = next.items.get_mut(item) {
        it.add_line(now, line);
    }
    Ok(work)
}

/// The run of Question `id` asked at `at` that still runs in `state`: its Question is a `qa`
/// Question of `item` whose run is [`QaRun::Running`] from `at`.
fn runs<'a>(
    state: &'a HudState,
    item: &ItemId,
    id: &QuestionId,
    at: &Timestamp,
) -> Option<&'a Question> {
    state.questions.get(id).filter(|question| {
        question.item() == Some(item)
            && matches!(question, Question::Qa { automated: Some(QaRun::Running { at: since }), .. } if since == at)
    })
}

/// What the run of Item `item`'s `qa` Question `id`, asked at `at`, came to (`outcome`), at
/// `now`; none when that run no longer runs (another run since, the card gone), so a late result
/// changes nothing. A hand answer came first: the run's result is dropped, the Question's
/// `automated` cleared, and the line [`RESULT_DROPPED`]. Else each test the run answered holds its
/// result (`QaTest.automated`, the screenshot as its asset), the run [`QaRun::Done`] and the line
/// "automated QA: <p> passed, <f> failed, <b> could not run"; or, for a run that failed, the run
/// [`QaRun::Failed`] with the reason and its line. The card stays open: the run never answers it.
#[must_use]
pub(crate) fn landed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (item, id, at): (&ItemId, &QuestionId, &Timestamp),
    outcome: &Result<Vec<RanTest>, String>,
    now: &Timestamp,
) -> Option<HudState> {
    let question = runs(state, item, id, at)?;
    let answered = hand_answered(state, inbox, item, id, question);
    let mut next = state.clone();
    let Some(Question::Qa {
        tests, automated, ..
    }) = next.questions.get_mut(id)
    else {
        return None;
    };
    let line = if answered {
        *automated = None;
        RESULT_DROPPED.to_owned()
    } else {
        match outcome {
            Ok(ran) => {
                for test in tests.iter_mut() {
                    test.automated = ran.iter().find(|r| r.id == test.id).map(|r| QaRunResult {
                        verdict: r.verdict,
                        evidence: r.evidence.clone(),
                        screenshot: r.shot.as_ref().map(|(asset, _)| asset.clone()),
                    });
                }
                *automated = Some(QaRun::Done { at: at.clone() });
                let count =
                    |verdict: QaRunVerdict| ran.iter().filter(|r| r.verdict == verdict).count();
                format!(
                    "automated QA: {} passed, {} failed, {} could not run",
                    count(QaRunVerdict::Passed),
                    count(QaRunVerdict::Failed),
                    count(QaRunVerdict::Blocked)
                )
            }
            Err(reason) => {
                *automated = Some(QaRun::Failed {
                    at: at.clone(),
                    reason: reason.clone(),
                });
                format!("{RUN_FAILED}{reason}")
            }
        }
    };
    if let Some(it) = next.items.get_mut(item) {
        it.add_line(now, line);
    }
    Some(next)
}

/// The run Item `item`'s open `qa` Question still runs in `state` (`automated` running), as the
/// work that asks it again: a reconcile hands it out once more after the engine died in it.
#[must_use]
pub(crate) fn running_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> Option<Work> {
    let (id, question) = open_card(state, inbox, item)?;
    let Question::Qa {
        automated: Some(QaRun::Running { at }),
        ..
    } = question
    else {
        return None;
    };
    Some(Work::RunQa {
        item: item.clone(),
        question: id.clone(),
        at: at.clone(),
    })
}

#[cfg(test)]
mod tests;
