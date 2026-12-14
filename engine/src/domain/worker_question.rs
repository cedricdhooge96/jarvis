//! A Worker's question (issue #62): its `QUESTION:` line and the Question it asks.
//!
//! - **The line** ([`QuestionLine::read`]): `QUESTION: <text>`, then, in either order, an
//!   optional ` | options: <a> / <b> / …` part (the Worker's own answers, two to
//!   [`MAX_OPTIONS`], each once in any case; an option named [`OTHER`] is left out, as the card
//!   offers the user's own answer itself) and the optional ` | recommended: <x>` part (D29).
//!   An options part that gives fewer than two options, or more than [`MAX_OPTIONS`], or an
//!   empty one, is no options part: it stays in the text, as before issue #62.
//! - **Yes or no without the marker** ([`reads_yes_no`]): a Worker that forgets
//!   ` | options: Yes / No` still asks a yes or no when its text is one question (it ends with
//!   its only `?`), its first word is an auxiliary or modal verb ([`AUXILIARIES`]) or a
//!   proposal's verb ([`PROPOSALS`]), and it offers no alternative (no word "or"). A
//!   recommendation that reads as neither Yes nor No keeps the question free text.
//! - **The Question** ([`QuestionLine::asked`]): with options, a `choice` of them, its
//!   `recommended` the option the Worker's recommendation names (word for word in any case, or
//!   its start, before a comma or a dash), and the rest of the recommendation its `why`; none
//!   when it names no option. Without, a `text` Question as before, the recommendation its
//!   prefill. Either way its `evidence` is [`asked_by_worker`]'s line, so the answer is queued
//!   for the Worker and relayed as the user's words (`relay::is_workers_question`): "Yes", "No"
//!   or the user's own text.
//! - **What the Worker checked** (issue #79): an optional ` | checked: <what it read>` part,
//!   anywhere after the text, rides in the Question's `evidence`
//!   (`worker::asked_by_worker_checked`), so each card shows what the Worker read before it
//!   asked.
//! - **A question about a fact** ([`asks_a_fact`]): a question the Worker can answer with its
//!   read commands ("Is #12 merged?", "Does src/a.rs exist?") is sent back to the Worker one
//!   time ([`read_it_message`], the history line [`sent_back_line`]) before a card opens;
//!   asked again right after ([`sent_back_last`]), it asks the user.
//! - **A question about writing the PR** ([`asks_a_pr_write`], issue #115): the Worker has no
//!   `gh` login (the session lock), so "I cannot run gh pr edit: how should the body get onto
//!   the PR?" goes back to it one time ([`pr_write_message`], the line
//!   [`pr_write_sent_back_line`]): Jarvis writes the PR from the PR text of its last message
//!   (`publish::edited_pr_text`). Asked again right after, it asks the user.

use super::ids::{ItemId, Timestamp};
use super::item::Item;
use super::question::{Question, YesNo};
use super::worker::{WorkerName, asked_by_worker_checked};

/// What leads the line's options part.
const OPTIONS_PART: &str = " | options: ";

/// What leads the line's recommendation (D29).
const RECOMMENDED_PART: &str = " | recommended: ";

/// What leads what the Worker checked before it asked (issue #79).
const CHECKED_PART: &str = " | checked: ";

/// What sits between two options.
const BETWEEN: &str = "/";

/// The most options a card shows (the HUD's `MAX_OPTIONS`).
pub(crate) const MAX_OPTIONS: usize = 5;

/// The option the card itself offers beside the Worker's: the user's own answer.
pub(crate) const OTHER: &str = "Other";

/// The auxiliary and modal verbs a yes or no question starts with.
pub(crate) const AUXILIARIES: [&str; 13] = [
    "Should", "Shall", "Can", "May", "Do", "Does", "Is", "Are", "Will", "Would", "Could", "Have",
    "Has",
];

/// The verbs a proposal starts with ("File the issue and mark #5 as blocked by it?").
pub(crate) const PROPOSALS: [&str; 15] = [
    "File", "Create", "Open", "Merge", "Mark", "Add", "Remove", "Delete", "Push", "Run", "Close",
    "Move", "Assign", "Proceed", "Continue",
];

/// The word that offers an alternative: a question with it is no yes or no.
const OR: &str = "or";

/// A Worker's `QUESTION:` line, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QuestionLine {
    /// The question.
    pub text: String,
    /// The Worker's own options; empty without an options part.
    pub options: Vec<String>,
    /// The Worker's own answer; none without the ` | recommended: ` part.
    pub recommended: Option<String>,
    /// What the Worker read before it asked; none without the ` | checked: ` part (issue #79).
    pub checked: Option<String>,
}

impl QuestionLine {
    /// The line after `QUESTION:`; none when its question is empty.
    #[must_use]
    pub(crate) fn read(rest: &str) -> Option<Self> {
        let (rest, checked) = split_checked(rest.trim());
        let (rest, options) = split_options(&rest);
        let (text, recommended) = match rest.rsplit_once(RECOMMENDED_PART) {
            Some((text, recommended)) => (
                text.trim(),
                Some(recommended.trim()).filter(|r| !r.is_empty()),
            ),
            None => (rest.trim(), None),
        };
        (!text.is_empty()).then(|| Self {
            text: text.to_owned(),
            options,
            recommended: recommended.map(str::to_owned),
            checked,
        })
    }

    /// The Question the line asks about Item `item`, by Worker `name`, at `asked_at` (see the
    /// module's head).
    #[must_use]
    pub(crate) fn asked(self, item: &ItemId, name: &WorkerName, asked_at: &Timestamp) -> Question {
        let Self {
            text,
            options,
            recommended,
            checked,
        } = self;
        let evidence = asked_by_worker_checked(name, checked.as_deref());
        let options = if !options.is_empty() {
            options
        } else if reads_yes_no(&text)
            && recommended
                .as_deref()
                .is_none_or(|said| picked(&YesNo::options(), said).is_some())
        {
            YesNo::options()
        } else {
            return Question::Text {
                item: Some(item.clone()),
                repo: None,
                question: text,
                recommended,
                evidence,
                options: Vec::new(),
                draft: None,
                asked_at: asked_at.clone(),
            };
        };
        let (recommended, why) = recommended
            .as_deref()
            .and_then(|said| picked(&options, said))
            .map_or((None, None), |(option, why)| (Some(option), why));
        Question::Choice {
            item: Some(item.clone()),
            repo: None,
            question: text,
            recommended,
            evidence,
            why,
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
            asked_at: asked_at.clone(),
        }
    }
}

/// `rest` without its ` | checked: ` part (up to the next options or recommendation part, or
/// its end), and what it says; `rest` as it is, and none, without one or with an empty one.
fn split_checked(rest: &str) -> (String, Option<String>) {
    let Some(at) = rest.rfind(CHECKED_PART) else {
        return (rest.to_owned(), None);
    };
    let (before, after) = (&rest[..at], &rest[at + CHECKED_PART.len()..]);
    let end = [OPTIONS_PART, RECOMMENDED_PART]
        .iter()
        .filter_map(|part| after.find(part))
        .min()
        .unwrap_or(after.len());
    let checked = after[..end].trim();
    if checked.is_empty() {
        return (rest.to_owned(), None);
    }
    (
        format!("{before}{}", &after[end..]),
        Some(checked.to_owned()),
    )
}

/// `rest` without its options part, and the options it gives (see the module's head); `rest`
/// as it is, and none, when it gives none.
fn split_options(rest: &str) -> (String, Vec<String>) {
    let Some((before, after)) = rest.rsplit_once(OPTIONS_PART) else {
        return (rest.to_owned(), Vec::new());
    };
    let (list, recommended) = match after.split_once(RECOMMENDED_PART) {
        Some((list, recommended)) => (list, Some(recommended)),
        None => (after, None),
    };
    let Some(options) = options_of(list) else {
        return (rest.to_owned(), Vec::new());
    };
    let rest = match recommended {
        Some(recommended) => format!("{before}{RECOMMENDED_PART}{recommended}"),
        None => before.to_owned(),
    };
    (rest, options)
}

/// The options of an options part's `list`; none when it gives fewer than two or more than
/// [`MAX_OPTIONS`], or an empty one.
fn options_of(list: &str) -> Option<Vec<String>> {
    let mut options: Vec<String> = Vec::new();
    for option in list.split(BETWEEN).map(str::trim) {
        if option.is_empty() {
            return None;
        }
        let known = |other: &str| other.eq_ignore_ascii_case(option);
        if known(OTHER) || options.iter().any(|seen| known(seen)) {
            continue;
        }
        options.push(option.to_owned());
    }
    (2..=MAX_OPTIONS)
        .contains(&options.len())
        .then_some(options)
}

/// Whether `question` reads as a yes or no question (the fallback, see the module's head).
#[must_use]
pub(crate) fn reads_yes_no(question: &str) -> bool {
    let question = question.trim();
    let Some(body) = question.strip_suffix('?') else {
        return false;
    };
    if body.contains('?') {
        return false;
    }
    let mut words = body
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()));
    let leads = words.next().is_some_and(|first| {
        AUXILIARIES
            .iter()
            .chain(PROPOSALS.iter())
            .any(|verb| verb.eq_ignore_ascii_case(first))
    });
    leads && !words.any(|word| word.eq_ignore_ascii_case(OR))
}

/// The option of `options` the recommendation `said` names, and the rest of it as its why: the
/// longest option `said` is, or starts with before a character that is no letter or digit, in
/// any case; none when it names none.
fn picked(options: &[String], said: &str) -> Option<(String, Option<String>)> {
    let said = said.trim();
    let mut by_length: Vec<&String> = options.iter().collect();
    by_length.sort_by_key(|option| std::cmp::Reverse(option.len()));
    by_length.into_iter().find_map(|option| {
        let head = said.get(..option.len())?;
        let rest = &said[option.len()..];
        let names = head.eq_ignore_ascii_case(option)
            && !rest.chars().next().is_some_and(char::is_alphanumeric);
        names.then(|| (option.clone(), why_of(rest)))
    })
}

/// The why after a recommendation's option: `rest` without its leading marks and blanks, its
/// first letter upper case; none when nothing is left.
fn why_of(rest: &str) -> Option<String> {
    let rest = rest
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .trim();
    let mut chars = rest.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

/// The verbs a question about a fact starts with: no modal verb, as "Should", "Can" or "Will"
/// asks for a decision.
const FACT_VERBS: [&str; 9] = [
    "Is", "Are", "Was", "Were", "Does", "Do", "Did", "Has", "Have",
];

/// The words that name a fact a Worker reads with git, the issue text or the code.
const FACT_WORDS: [&str; 10] = [
    "merged", "closed", "landed", "released", "pushed", "deployed", "exist", "exists", "already",
    "fixed",
];

/// The phrases that name the default branch.
const DEFAULT_BRANCH: [&str; 5] = [
    "default branch",
    "on main",
    "on master",
    "into main",
    "into master",
];

/// Whether `question` asks about a fact the Worker can read itself (issue #79): it starts with
/// a verb of [`FACT_VERBS`] and names a word of [`FACT_WORDS`] or the default branch
/// ([`DEFAULT_BRANCH`]), in any case: "Is the fix of #12 on the default branch already?",
/// "Does src/export.rs exist?". A question that starts with a modal verb ("Should I wait until
/// #12 is merged?") asks for a decision.
#[must_use]
pub(crate) fn asks_a_fact(question: &str) -> bool {
    let lower = question.trim().to_lowercase();
    let mut words = lower
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()));
    let leads = words.next().is_some_and(|first| {
        FACT_VERBS
            .iter()
            .any(|verb| verb.eq_ignore_ascii_case(first))
    });
    leads
        && (words.any(|word| FACT_WORDS.contains(&word))
            || DEFAULT_BRANCH.iter().any(|phrase| lower.contains(phrase)))
}

/// The lead of the history line of a question sent back to the Worker to read (issue #79).
const SENT_BACK: &str = "question sent back to read: ";

/// The history line of the question `question` sent back to the Worker to read.
#[must_use]
pub(crate) fn sent_back_line(question: &str) -> String {
    format!("{SENT_BACK}{question}")
}

/// Whether `item`'s newest question or end line is a question sent back to read
/// ([`sent_back_line`]) or about writing the PR ([`pr_write_sent_back_line`]), not a Question asked (`asked: `) or a commit (`ready at `,
/// `fixed at `): the Worker asks again right after, so its question goes to the user.
#[must_use]
pub(crate) fn sent_back_last(item: &Item) -> bool {
    item.history
        .values()
        .rev()
        .find(|line| {
            [
                SENT_BACK,
                PR_WRITE_SENT_BACK,
                "asked: ",
                "ready at ",
                "fixed at ",
            ]
            .iter()
            .any(|lead| line.starts_with(lead))
        })
        .is_some_and(|line| line.starts_with(SENT_BACK) || line.starts_with(PR_WRITE_SENT_BACK))
}

/// The `read:` message that sends a question about a fact back to the Worker (issue #79).
#[must_use]
pub(crate) fn read_it_message(question: &str) -> String {
    format!(
        "read: Your question asks for a fact that you can read yourself: '{question}' Read it \
         with your read commands: git (for example 'git fetch origin', then 'git log' or 'git \
         branch -r --contains <commit>'), the issue text in your prompt, and the code. Then go on \
         with your work, and end with your last line as before. Ask a QUESTION only for a \
         decision that the user must make, and add ' | checked: <what you read and what it \
         showed>' before ' | recommended:'."
    )
}

/// The words that name the GitHub CLI or GitHub itself (issue #115).
const GITHUB_WORDS: [&str; 2] = ["gh", "github"];

/// The words that name a part of a PR Jarvis writes (issue #115).
const PR_PARTS: [&str; 3] = ["body", "title", "description"];

/// The `gh pr` commands that write the PR's title and body (issue #115).
const PR_WRITES: [&str; 2] = ["edit", "create"];

/// Whether `question` asks how to write the Worker's PR on GitHub (issue #115): it names
/// `gh pr edit` or `gh pr create` ("I cannot run gh pr edit"), or it names `gh` or GitHub, the PR ("PR" or "pull
/// request") and a part of it ([`PR_PARTS`]), in any case. The Worker has no `gh` login by
/// design (the session lock): Jarvis writes the PR from the PR text of its last message, so
/// the question goes back to it ([`pr_write_message`]). A question about the PR's words with
/// no `gh` or GitHub in it ("Should the PR title name the issue?") asks for a decision.
#[must_use]
pub(crate) fn asks_a_pr_write(question: &str) -> bool {
    let lower = question.to_lowercase();
    let words: Vec<&str> = lower
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|word| !word.is_empty())
        .collect();
    let has = |set: &[&str]| words.iter().any(|word| set.contains(word));
    let runs_gh_pr = words
        .windows(3)
        .any(|run| run[..2] == ["gh", "pr"] && PR_WRITES.contains(&run[2]));
    let names_the_pr = has(&["pr"]) || lower.contains("pull request");
    runs_gh_pr || (has(&GITHUB_WORDS) && names_the_pr && has(&PR_PARTS))
}

/// The lead of the history line of a question about writing the PR sent back to the Worker
/// (issue #115).
const PR_WRITE_SENT_BACK: &str = "question sent back: Jarvis writes the PR: ";

/// The history line of the question `question` about writing the PR, sent back to the Worker.
#[must_use]
pub(crate) fn pr_write_sent_back_line(question: &str) -> String {
    format!("{PR_WRITE_SENT_BACK}{question}")
}

/// The `pr-edit:` message that sends a question about writing the PR back to the Worker (issue
/// #115): Jarvis writes the PR from the PR text of its last message.
#[must_use]
pub(crate) fn pr_write_message() -> String {
    "pr-edit: You have no GitHub login, by design, and you need none: Jarvis writes the PR for \
     you. Put the PR text in your last message, not in a file: a line 'Title: <the PR title>', \
     then the whole PR body, above your 'Reply' and 'Dispute' blocks and your last line. When \
     your PR is open, Jarvis edits its title and body to that text after your turn; before it \
     is open, Jarvis opens it with that text. Then go on with your work, and end with your last \
     line as before."
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(rest: &str) -> QuestionLine {
        QuestionLine::read(rest).unwrap()
    }

    fn asked(rest: &str) -> Question {
        line(rest).asked(
            &ItemId::new("acme-demo-5475").unwrap(),
            &WorkerName::new("gh-5475").unwrap(),
            &Timestamp::new("2026-12-02T10:00:00.000Z").unwrap(),
        )
    }

    /// The maintainer's question of 2026-12-02 (issue #62), with no options part.
    const FILE_THE_ISSUE: &str = "File the backend issue from backend-issue-draft.md in \
        acme/api (assign ann, project \"Backend\"), and mark #5475 as blocked by it?";

    #[test]
    fn the_fallback_reads_these_questions_as_yes_or_no() {
        for (question, yes_no) in [
            (FILE_THE_ISSUE, true),
            ("Should I add the index?", true),
            ("shall I check the audit list once more?", true),
            ("Can the migration run now?", true),
            ("May I delete the old fixture?", true),
            ("Do the audit entries use UTC?", true),
            ("Does the export keep the header?", true),
            ("Is the old endpoint still used?", true),
            ("Are both tests flaky?", true),
            ("Will a re-run fix it?", true),
            ("Would a smaller page size do?", true),
            ("Could I drop the shim?", true),
            ("Have you seen this before?", true),
            ("Has the API changed?", true),
            ("Create the follow-up issue?", true),
            ("Open a PR on acme/api?", true),
            ("Merge the two migrations?", true),
            ("Mark #12 as a duplicate?", true),
            ("Add a test for the empty list?", true),
            ("Remove the flag?", true),
            ("Delete the branch?", true),
            ("Push the fix to the PR's branch?", true),
            ("Run the slow suite once?", true),
            ("Close #12 as done?", true),
            ("Move the card to In Review?", true),
            ("Assign the issue to ann?", true),
            ("Proceed with the rename?", true),
            ("Continue with the second part?", true),
            ("\"Should\" I keep the alias?", true),
            // Not a yes or no: an alternative, an open question, no question mark, two questions.
            ("Should the file be runs.csv or data.csv?", false),
            ("Should I run it now, OR wait for the review?", false),
            ("Which time zone do the audit entries use?", false),
            ("What does the export name the file?", false),
            ("Anything else?", false),
            ("approve the spec at docs/spec.md", false),
            ("Should I add the index", false),
            ("Is it UTC? Should I convert it?", false),
            ("Fix the test?", false),
            ("T1: should the limit be 10?", false),
            ("?", false),
            ("", false),
        ] {
            assert_eq!(reads_yes_no(question), yes_no, "{question}");
        }
    }

    #[test]
    fn a_line_without_an_options_part_reads_as_before() {
        for (rest, text, recommended) in [
            (
                "Which schema? | recommended: the new one",
                "Which schema?",
                Some("the new one"),
            ),
            (
                "Keep a | b or | recommended: c? | recommended: c",
                "Keep a | b or | recommended: c?",
                Some("c"),
            ),
            (
                "approve the spec at docs/spec.md",
                "approve the spec at docs/spec.md",
                None,
            ),
        ] {
            assert_eq!(
                line(rest),
                QuestionLine {
                    text: text.to_owned(),
                    options: Vec::new(),
                    recommended: recommended.map(str::to_owned),
                    checked: None,
                },
                "{rest}"
            );
        }
        assert_eq!(QuestionLine::read("   "), None);
    }

    #[test]
    fn the_options_part_gives_the_workers_options_before_or_after_the_recommendation() {
        let expected = QuestionLine {
            text: "File the issue?".to_owned(),
            options: vec!["Yes".to_owned(), "No".to_owned()],
            recommended: Some("Yes".to_owned()),
            checked: None,
        };
        assert_eq!(
            line("File the issue? | options: Yes / No | recommended: Yes"),
            expected
        );
        assert_eq!(
            line("File the issue? | recommended: Yes | options: Yes / No"),
            expected
        );
        assert_eq!(
            line("File the issue? | options: Yes/No | recommended: Yes"),
            expected
        );
        assert_eq!(
            line("Which page size? | options: 10 / 50 / 100"),
            QuestionLine {
                text: "Which page size?".to_owned(),
                options: vec!["10".to_owned(), "50".to_owned(), "100".to_owned()],
                recommended: None,
                checked: None,
            }
        );
    }

    #[test]
    fn other_and_a_repeated_option_are_left_out() {
        assert_eq!(
            line("Ship it? | options: Yes / yes / No / Other").options,
            ["Yes", "No"]
        );
    }

    #[test]
    fn an_options_part_of_one_or_six_or_an_empty_option_stays_in_the_text() {
        for rest in [
            "Ship it? | options: Yes",
            "Ship it? | options: Yes / Other",
            "Ship it? | options: a / b / c / d / e / f",
            "Ship it? | options: Yes / / No",
        ] {
            let read = line(rest);
            assert_eq!(
                (read.text.as_str(), read.options.len()),
                (rest, 0),
                "{rest}"
            );
        }
    }

    #[test]
    fn the_maintainers_question_asks_yes_and_no_with_its_recommendation_and_why() {
        let rest = format!("{FILE_THE_ISSUE} | recommended: yes, the draft is complete");
        let Question::Choice {
            question,
            options,
            recommended,
            why,
            evidence,
            item,
            ..
        } = asked(&rest)
        else {
            panic!("a choice");
        };
        assert_eq!(question, FILE_THE_ISSUE);
        assert_eq!(options, ["Yes", "No"]);
        assert_eq!(recommended.as_deref(), Some("Yes"));
        assert_eq!(why.as_deref(), Some("The draft is complete"));
        assert_eq!(evidence, "asked by worker gh-5475");
        assert_eq!(item.unwrap().as_str(), "acme-demo-5475");
    }

    /// `fixtures/samples/question-choice-worker.json` is the Question such a line asks.
    #[test]
    fn the_sample_is_the_choice_a_yes_or_no_line_asks() {
        let sample: Question = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-choice-worker.json"
        ))
        .unwrap();
        let line = line(
            "File the backend issue from backend-issue-draft.md in acme/api (assign ann, project \
             \"Backend\"), and mark #15 as blocked by it? | options: Yes / No | recommended: Yes, \
             the draft is complete and #15 cannot ship before the endpoint exists.",
        );
        assert_eq!(
            line.asked(
                &ItemId::new("acme-demo-15").unwrap(),
                &WorkerName::new("gh-15").unwrap(),
                &Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            ),
            sample
        );
    }

    #[test]
    fn the_workers_own_options_ask_a_choice_of_them() {
        let Question::Choice {
            options,
            recommended,
            why,
            ..
        } = asked("Which page size? | options: 10 / 50 / 100 | recommended: 50")
        else {
            panic!("a choice");
        };
        assert_eq!(options, ["10", "50", "100"]);
        assert_eq!((recommended.as_deref(), why), (Some("50"), None));
    }

    #[test]
    fn the_recommendation_names_the_longest_option_it_starts_with_and_never_a_part_of_a_word() {
        let options = ["No".to_owned(), "No, wait for the blocker".to_owned()];
        assert_eq!(
            picked(&options, "No, wait for the blocker"),
            Some(("No, wait for the blocker".to_owned(), None))
        );
        assert_eq!(
            picked(&options, "no - it is too early"),
            Some(("No".to_owned(), Some("It is too early".to_owned())))
        );
        assert_eq!(picked(&options, "Not yet"), None);
        assert_eq!(picked(&YesNo::options(), "Yesterday's"), None);
        assert_eq!(
            picked(&YesNo::options(), "YES."),
            Some(("Yes".to_owned(), None))
        );
    }

    #[test]
    fn a_recommendation_that_names_no_option_leaves_the_choice_with_none() {
        let Question::Choice {
            recommended, why, ..
        } = asked("Ship it? | options: Yes / No | recommended: after the review")
        else {
            panic!("a choice");
        };
        assert_eq!((recommended, why), (None, None));
    }

    #[test]
    fn a_question_that_is_no_yes_or_no_stays_free_text_as_before() {
        for (rest, recommended) in [
            (
                "Which time zone do the audit entries use? | recommended: UTC",
                Some("UTC"),
            ),
            ("approve the spec at docs/spec.md", None),
            // The fallback's question with a recommendation that is neither Yes nor No.
            (
                "Should the CSV be named runs.csv? | recommended: runs.csv",
                Some("runs.csv"),
            ),
        ] {
            let read = line(rest);
            assert_eq!(
                asked(rest),
                Question::Text {
                    item: Some(ItemId::new("acme-demo-5475").unwrap()),
                    repo: None,
                    question: read.text,
                    recommended: recommended.map(str::to_owned),
                    evidence: "asked by worker gh-5475".to_owned(),
                    options: Vec::new(),
                    draft: None,
                    asked_at: Timestamp::new("2026-12-02T10:00:00.000Z").unwrap(),
                },
                "{rest}"
            );
        }
    }

    /// Issue #79: the ` | checked: ` part reads before or after the other parts, and rides in
    /// the Question's evidence, which still marks it as the Worker's.
    #[test]
    fn what_the_worker_checked_rides_in_the_evidence_in_any_order() {
        const CHECKED: &str = "git log origin/main shows no commit that names #12";
        for rest in [
            format!(
                "Ship the fix without #12? | checked: {CHECKED} | options: Yes / No | recommended: Yes"
            ),
            format!(
                "Ship the fix without #12? | options: Yes / No | checked: {CHECKED} | recommended: Yes"
            ),
            format!(
                "Ship the fix without #12? | options: Yes / No | recommended: Yes | checked: {CHECKED}"
            ),
        ] {
            let read = line(&rest);
            assert_eq!(read.text, "Ship the fix without #12?", "{rest}");
            assert_eq!(read.checked.as_deref(), Some(CHECKED), "{rest}");
            let question = asked(&rest);
            let Question::Choice {
                options,
                recommended,
                evidence,
                ..
            } = &question
            else {
                panic!("{rest}: a choice");
            };
            assert_eq!(options, &["Yes", "No"], "{rest}");
            assert_eq!(recommended.as_deref(), Some("Yes"), "{rest}");
            assert_eq!(
                evidence,
                &format!("asked by worker gh-5475. Checked: {CHECKED}"),
                "{rest}"
            );
            assert!(
                crate::domain::relay::is_workers_question(&question),
                "{rest}"
            );
        }
        // An empty part is no part, and a line without one keeps the plain evidence.
        assert_eq!(line("Which page size? | checked: ").checked, None);
        let Question::Text { evidence, .. } = asked("Which page size?") else {
            panic!("free text");
        };
        assert_eq!(evidence, "asked by worker gh-5475");
    }

    #[test]
    fn these_questions_ask_a_fact_and_these_a_decision() {
        for (question, fact) in [
            // The maintainer's question of 2026-12-02 and its kind.
            ("Is the fix of #12 on the default branch already?", true),
            ("Is #12 merged?", true),
            ("Has acme/api#7 been merged into main?", true),
            ("Does src/export.rs exist?", true),
            ("Are the old fixtures already removed?", true),
            ("Was #40 closed?", true),
            ("Is the bug fixed on master?", true),
            // A decision, or no fact word.
            ("Should I wait until #12 is merged?", false),
            ("Can I merge the two migrations?", false),
            ("Is the old endpoint still used?", false),
            ("Which branch?", false),
            ("Do the audit entries use UTC?", false),
            ("Merge the two migrations?", false),
            ("", false),
        ] {
            assert_eq!(asks_a_fact(question), fact, "{question}");
        }
    }

    #[test]
    fn these_questions_ask_how_to_write_the_pr_and_these_ask_something_else() {
        for (question, write) in [
            // Issue #115's question, word for word, and its kind.
            (
                "gh is not signed in on this machine, so I cannot run gh pr edit. How should the \
                 body get onto the PR?",
                true,
            ),
            ("I cannot run `gh pr edit`. What now?", true),
            (
                "gh has no login here. How do I update the PR description?",
                true,
            ),
            (
                "GitHub refuses my token: how do I change the pull request title?",
                true,
            ),
            ("Should I run gh pr create or wait for Jarvis?", true),
            // A decision about the PR's words, or no PR at all.
            ("Should the PR title name the issue number?", false),
            ("gh is not signed in. How do I read issue #12?", false),
            ("Which body text do you want for the release notes?", false),
            // A thread's answer is a `Reply` block, not a PR write.
            (
                "I cannot run gh pr comment. How do I answer T1 on the PR?",
                false,
            ),
            ("gh is signed out: what text goes into the PR?", false),
            ("", false),
        ] {
            assert_eq!(asks_a_pr_write(question), write, "{question}");
        }
    }
}
