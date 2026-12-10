//! Whether a change needs manual QA (issue #77): a pure rule over the paths the change touches
//! (`Item::changed_paths_at`, the Checks' diff against the default branch), judged once per
//! commit after the Checks and the Review passed, before step 10's serve.
//!
//! - **No manual QA**: every file is a test, documentation or config file. The Item waits on
//!   the decision card `<item>-qa-need-<k>` ("No manual QA: test files only"): Skip QA (the
//!   recommendation) goes on to the publish, Run QA anyway runs today's QA. No serve, no dev
//!   server check and no QA author call runs before the answer.
//! - **Full QA**: a file a person sees (a UI file) or a sign-in or auth path changed (a test
//!   file never counts). The QA runs as before; its `qa` card shows the decision
//!   (`Question::Qa.qa_decision`) and offers Skip QA (`relay::qa_relay` reads it as the Worker's
//!   `qa: none, you skipped manual QA`).
//! - **The QA author's plan**: any other change, or a change whose paths were not read (no
//!   Checks ran): today's path, where the author may still answer `none`.
//!
//! The decision is kept on the Item ([`QaDecision`], engine-only) with the commit it was judged
//! at, so a later entry at the same commit (a restart, a retry, the answer) reads it again; a new
//! commit is judged afresh. The PR body states it ([`QaDecision::pr_line`], at the head of
//! `publish::manual_qa`).
//!
//! The rule never calls a model (the trade-off of issue #77): the file list decides the clear
//! cases, and the QA author, which reads the diff, stays the judge of the rest. Production-only
//! behaviour is not read from paths: the author's serve mode (issue #85) covers it.

use serde::{Deserialize, Serialize};

use super::checks;
use super::flow_step::FlowStep;
use super::ids::{ItemId, QuestionId, Timestamp};
use super::item::Item;
use super::question::Question;
use super::step_strip::enter_step;
use super::worker::sha12;

/// The lead of the decision's line and card when no manual QA is needed.
pub(crate) const NO_MANUAL_QA: &str = "No manual QA: ";
/// The lead of the decision's line when the change needs full QA.
pub(crate) const FULL_QA: &str = "Full QA: ";
/// The answer that skips the QA (the decision card's recommendation, and the `qa` card's).
pub const SKIP_QA: &str = "Skip QA";
/// The decision card's answer that runs the QA all the same.
pub const RUN_QA_ANYWAY: &str = "Run QA anyway";
/// The Item's `next` while its decision card waits.
pub const QA_DECISION_WAITS: &str = "waits for your QA decision";
/// What the Worker is told when the user skips the QA on its `qa` card.
pub(crate) const YOU_SKIPPED: &str = "you skipped manual QA";
/// The lead of the decision card's id after the Item's: `<item>-qa-need-<k>`.
const CARD_LEAD: &str = "-qa-need";
/// The most paths the card's evidence names.
const MOST_NAMED: usize = 5;

/// What the rule says of a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Judged {
    /// No manual QA, and why (`test files only`).
    NoQa(&'static str),
    /// Full QA, and why (`a UI file changed: <path>`).
    Full(String),
    /// The rule cannot place the change: the QA author's plan decides.
    Author,
}

/// What one changed file is, for the rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Test,
    Docs,
    Config,
    Auth,
    Ui,
    Other,
}

/// The words of a sign-in or auth path, in a lower-case path.
const AUTH_WORDS: [&str; 10] = [
    "auth", "login", "logout", "signin", "sign-in", "sign_in", "signup", "sign-up", "sign_up",
    "password",
];

/// The extensions of a file a person sees.
const UI_EXTENSIONS: [&str; 11] = [
    "tsx", "jsx", "vue", "svelte", "astro", "html", "htm", "css", "scss", "sass", "less",
];

/// The folders of a file a person sees.
const UI_FOLDERS: [&str; 4] = ["components", "pages", "views", "screens"];

/// The extensions of a documentation file.
const DOC_EXTENSIONS: [&str; 5] = ["md", "mdx", "rst", "txt", "adoc"];

/// The extensions of a config file.
const CONFIG_EXTENSIONS: [&str; 8] = ["json", "toml", "yaml", "yml", "ini", "cfg", "lock", "conf"];

/// Whether a lower-case path with these `folders` and this file `extension` is a file a person
/// sees.
fn shows_a_ui(folders: &[&str], extension: &str) -> bool {
    UI_EXTENSIONS.contains(&extension) || folders.iter().any(|f| UI_FOLDERS.contains(f))
}

/// The first of `paths` that renders (issue #131): a file a person sees, a sign-in page too, never
/// a test file. A change with one renders differently, so its PR shows screenshots.
#[must_use]
pub(crate) fn first_rendering_file(paths: &[String]) -> Option<&str> {
    paths.iter().map(String::as_str).find(|path| {
        let lower = path.to_ascii_lowercase();
        let segments: Vec<&str> = lower.split('/').collect();
        let name = segments.last().copied().unwrap_or_default();
        let folders = &segments[..segments.len().saturating_sub(1)];
        let extension = name
            .rsplit_once('.')
            .map(|(_, ext)| ext)
            .unwrap_or_default();
        kind_of(path) != Kind::Test && shows_a_ui(folders, extension)
    })
}

/// What `path` is. A test file first, so `SignIn.test.tsx` is a test, not a sign-in page.
fn kind_of(path: &str) -> Kind {
    let lower = path.to_ascii_lowercase();
    let segments: Vec<&str> = lower.split('/').collect();
    let name = segments.last().copied().unwrap_or_default();
    let folders = &segments[..segments.len().saturating_sub(1)];
    let extension = name
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .unwrap_or_default();
    let test_folder = folders.iter().any(|folder| {
        matches!(
            *folder,
            "test" | "tests" | "__tests__" | "e2e" | "spec" | "testdata" | "__snapshots__"
        )
    });
    let test_name = name.contains(".test.")
        || name.contains(".spec.")
        || name.contains("_test.")
        || name.starts_with("test_");
    if test_folder || test_name {
        return Kind::Test;
    }
    if AUTH_WORDS.iter().any(|word| lower.contains(word)) {
        return Kind::Auth;
    }
    if shows_a_ui(folders, extension) {
        return Kind::Ui;
    }
    if folders.first() == Some(&"docs")
        || DOC_EXTENSIONS.contains(&extension)
        || name.starts_with("license")
    {
        return Kind::Docs;
    }
    if folders.first() == Some(&".github")
        || CONFIG_EXTENSIONS.contains(&extension)
        || (name.starts_with('.') && !name[1..].contains('.'))
        || name.starts_with(".env")
    {
        return Kind::Config;
    }
    Kind::Other
}

/// The rule over the paths `paths` a change touches: none (not read) or none at all is the QA
/// author's to judge.
#[must_use]
pub fn judge(paths: Option<&[String]>) -> Judged {
    let Some(paths) = paths.filter(|paths| !paths.is_empty()) else {
        return Judged::Author;
    };
    let kinds: Vec<(&String, Kind)> = paths.iter().map(|path| (path, kind_of(path))).collect();
    let first = |wanted: Kind| {
        kinds
            .iter()
            .find(|(_, kind)| *kind == wanted)
            .map(|(path, _)| *path)
    };
    if let Some(path) = first(Kind::Auth) {
        return Judged::Full(format!("a sign-in or auth file changed: {path}"));
    }
    if let Some(path) = first(Kind::Ui) {
        return Judged::Full(format!("a UI file changed: {path}"));
    }
    if first(Kind::Other).is_some() {
        return Judged::Author;
    }
    let only = |wanted: Kind| kinds.iter().all(|(_, kind)| *kind == wanted);
    Judged::NoQa(if only(Kind::Test) {
        "test files only"
    } else if only(Kind::Docs) {
        "documentation only"
    } else if only(Kind::Config) {
        "config files only"
    } else {
        "test, documentation and config files only"
    })
}

/// The decision the rule took, kept on the Item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "need")]
pub enum QaNeed {
    /// No manual QA, and why.
    None {
        /// Why, such as `test files only`.
        reason: String,
    },
    /// Full QA, and why.
    Full {
        /// Why, such as `a UI file changed: <path>`.
        reason: String,
    },
}

impl QaNeed {
    /// The decision and its reason, as the history, the card and the PR body say it.
    #[must_use]
    pub fn line(&self) -> String {
        match self {
            Self::None { reason } => format!("{NO_MANUAL_QA}{reason}"),
            Self::Full { reason } => format!("{FULL_QA}{reason}"),
        }
    }
}

/// The user's answer to the decision card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QaChoice {
    /// Skip QA: the publish, with no manual QA.
    SkipQa,
    /// Run QA anyway: today's QA.
    RunAnyway,
}

impl QaChoice {
    /// The card's option of this answer.
    #[must_use]
    pub fn words(self) -> &'static str {
        match self {
            Self::SkipQa => SKIP_QA,
            Self::RunAnyway => RUN_QA_ANYWAY,
        }
    }

    /// The answer `words` names (any case), if any.
    #[must_use]
    pub fn read(words: &str) -> Option<Self> {
        let words = words.trim();
        [Self::SkipQa, Self::RunAnyway]
            .into_iter()
            .find(|choice| words.eq_ignore_ascii_case(choice.words()))
    }
}

/// Engine-only (`Item.qaDecision`): the decision on the Item's change at a commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QaDecision {
    /// The commit it was judged at, in its 12-character form.
    pub sha: String,
    /// The decision and its reason.
    #[serde(flatten)]
    pub need: QaNeed,
    /// The decision card, once asked (only for no manual QA).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<QuestionId>,
    /// The user's answer to the card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<QaChoice>,
}

impl QaDecision {
    /// Whether it waits for its card to be asked.
    #[must_use]
    pub fn wants_a_card(&self) -> bool {
        matches!(self.need, QaNeed::None { .. }) && self.card.is_none() && self.choice.is_none()
    }

    /// The PR body's line: the decision and its reason, then the user's choice when they made
    /// one (`skipped_on_card`: Skip QA on the `qa` card of a full QA).
    #[must_use]
    pub fn pr_line(&self, skipped_on_card: bool) -> String {
        let choice = self
            .choice
            .or_else(|| skipped_on_card.then_some(QaChoice::SkipQa));
        match choice {
            Some(choice) => format!(
                "QA decision: {}. You chose {}.",
                self.need.line(),
                choice.words()
            ),
            None => format!("QA decision: {}", self.need.line()),
        }
    }
}

/// What step 10 does at the commit `sha` of `item` ([`gate`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// The QA runs (full QA, the author's plan, or Run QA anyway).
    Runs,
    /// The user skipped it: on to the publish.
    Skips,
    /// The decision card waits.
    Waits,
}

/// Step 10's decision for `item` at the commit `sha`: the kept decision of that commit, else
/// the rule's ([`judge`]) over the change's paths at that commit, written once on the history
/// and kept. A no-QA decision the user has not answered waits at [`FlowStep::Qa`], `next`
/// [`QA_DECISION_WAITS`].
pub fn gate(item: &mut Item, sha: &str, now: &Timestamp) -> Gate {
    let kept = item
        .qa_decision
        .as_ref()
        .filter(|decision| checks::same_commit(&decision.sha, sha))
        .map(|decision| (decision.need.clone(), decision.choice));
    let (need, choice) = if let Some(kept) = kept {
        kept
    } else {
        let need = match judge(item.changed_paths_at(Some(sha))) {
            Judged::Author => {
                item.qa_decision = None;
                return Gate::Runs;
            }
            Judged::NoQa(reason) => QaNeed::None {
                reason: reason.to_owned(),
            },
            Judged::Full(reason) => QaNeed::Full { reason },
        };
        item.add_line(now, need.line());
        item.qa_decision = Some(QaDecision {
            sha: sha12(sha).to_owned(),
            need: need.clone(),
            card: None,
            choice: None,
        });
        (need, None)
    };
    match (need, choice) {
        (_, Some(QaChoice::SkipQa)) => Gate::Skips,
        (QaNeed::Full { .. }, None) | (_, Some(QaChoice::RunAnyway)) => Gate::Runs,
        (QaNeed::None { .. }, None) => {
            enter_step(item, Some(FlowStep::Qa), now);
            item.next = Some(QA_DECISION_WAITS.to_owned());
            Gate::Waits
        }
    }
}

/// The prefix of Item `item`'s decision card ids: `<item>-qa-need`.
#[must_use]
pub fn card_prefix(item: &ItemId) -> String {
    format!("{}{CARD_LEAD}", item.as_str())
}

/// Whether `question` (id `id`) is a decision card: a `choice` whose id is
/// `<its item>-qa-need-<k>`.
#[must_use]
pub fn is_card(id: &QuestionId, question: &Question) -> bool {
    let Some(item) = question
        .item()
        .filter(|_| matches!(question, Question::Choice { .. }))
    else {
        return false;
    };
    id.as_str()
        .strip_prefix(&format!("{}-", card_prefix(item)))
        .is_some_and(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()))
}

/// The decision card of Item `item` for `decision`, naming the changed `paths`: "No manual QA:
/// <reason>", Skip QA (recommended) or Run QA anyway.
#[must_use]
pub fn card(
    item: &ItemId,
    decision: &QaDecision,
    paths: Option<&[String]>,
    now: &Timestamp,
) -> Question {
    let named = paths.map_or_else(String::new, |paths| {
        let first = paths
            .iter()
            .take(MOST_NAMED)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let more = paths.len().saturating_sub(MOST_NAMED);
        let more = if more > 0 {
            format!(", and {more} more")
        } else {
            String::new()
        };
        format!(" The change at {} touches {first}{more}.", decision.sha)
    });
    Question::Choice {
        item: Some(item.clone()),
        repo: None,
        question: decision.need.line(),
        recommended: Some(SKIP_QA.to_owned()),
        why: Some("No file of the change is one a person tests by hand.".to_owned()),
        evidence: format!(
            "Jarvis read the change's files.{named} {SKIP_QA} opens the PR with no manual QA; \
             {RUN_QA_ANYWAY} serves the change and asks for a QA plan."
        ),
        options: vec![SKIP_QA.to_owned(), RUN_QA_ANYWAY.to_owned()],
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
    }
}

/// The decision `item` keeps for the commit `sha`, as its `qa` card shows it; none when the
/// QA author's plan decided.
#[must_use]
pub fn card_line(item: &Item, sha: &str) -> Option<String> {
    item.qa_decision
        .as_ref()
        .filter(|decision| checks::same_commit(&decision.sha, sha))
        .map(|decision| decision.need.line())
}

/// Whether `answer` to a `qa` card is its Skip QA (issue #77).
#[must_use]
pub fn is_skip(answer: &str) -> bool {
    QaChoice::read(answer) == Some(QaChoice::SkipQa)
}

#[cfg(test)]
mod tests {
    use super::{Judged, judge};

    fn judged(paths: &[&str]) -> Judged {
        let paths: Vec<String> = paths.iter().map(|path| (*path).to_owned()).collect();
        judge(Some(&paths))
    }

    #[test]
    fn test_files_only_need_no_manual_qa() {
        assert_eq!(
            judged(&[
                "src/sort.test.ts",
                "tests/e2e/sort.spec.ts",
                "engine/src/domain/rules/tests/qa_need.rs",
                "pkg/sort_test.go",
                "ui/src/components/__tests__/Button.tsx",
            ]),
            Judged::NoQa("test files only")
        );
    }

    #[test]
    fn docs_and_config_only_need_no_manual_qa() {
        assert_eq!(
            judged(&["README.md", "docs/guide.html"]),
            Judged::Full("a UI file changed: docs/guide.html".to_owned()),
            "an HTML page is seen, even in docs"
        );
        assert_eq!(
            judged(&["README.md", "docs/dev-env.md"]),
            Judged::NoQa("documentation only")
        );
        assert_eq!(
            judged(&[".github/workflows/app.yml", "Cargo.toml", ".nvmrc"]),
            Judged::NoQa("config files only")
        );
        assert_eq!(
            judged(&["src/sort.test.ts", "README.md", "package.json"]),
            Judged::NoQa("test, documentation and config files only")
        );
    }

    #[test]
    fn a_sign_in_or_ui_file_needs_full_qa_and_a_test_of_it_does_not() {
        assert_eq!(
            judged(&["src/pages/SignIn.tsx"]),
            Judged::Full("a sign-in or auth file changed: src/pages/SignIn.tsx".to_owned())
        );
        assert_eq!(
            judged(&["src/sort.ts", "server/auth/session.rs"]),
            Judged::Full("a sign-in or auth file changed: server/auth/session.rs".to_owned())
        );
        assert_eq!(
            judged(&["src/sort.ts", "ui/src/components/Card.tsx"]),
            Judged::Full("a UI file changed: ui/src/components/Card.tsx".to_owned())
        );
        assert_eq!(
            judged(&["src/pages/SignIn.test.tsx"]),
            Judged::NoQa("test files only")
        );
    }

    #[test]
    fn other_changes_and_an_unread_change_go_to_the_qa_author() {
        assert_eq!(judged(&["src/sort.ts", "src/sort.test.ts"]), Judged::Author);
        assert_eq!(judge(None), Judged::Author);
        assert_eq!(judge(Some(&[])), Judged::Author);
    }
}
