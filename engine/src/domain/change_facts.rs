//! The change facts of a review item (the Review desk): what GitHub says a PR changes, read
//! with no token ([`change_facts`] over a [`PrFiles`] read, `Work::ReadChanges`). Every fact
//! that was not read stays unknown (`None` or `false`), and an unknown fact never admits a row
//! to the read by rule or to the fast lane.
//!
//! The facts trust only what a person with push or triage access cannot forge: a commit is the
//! bot's only when GitHub signed it for the bot (a git author is a field anyone can set), and
//! the bump kind comes from the bot's signed commit lines (`update-type:`), never from the PR's
//! title. Dependabot's real PRs (the plan's Task 2 Step 3) give the only positive evidence of
//! "no security fix": a version update's trailer has `update-type:` lines and its body lacks
//! [`SECURITY_FOOTER`]; a security update has the footer and no `update-type:` line. A missing
//! security label proves nothing: Dependabot adds none by default.
//!
//! [`kind_of_path`] is the strict test of a docs-only or tests-only change (golden cases in
//! `fixtures/change-kind-cases.json`), not `qa_need::kind_of`, which asks another question
//! (does a change need manual QA).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::review_items::{RequestedReview, trusted_bot_login};

/// What kind of change a PR is, from its files and its bot's signed commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ChangeKind {
    /// A dependency bump: lock and manifest files only.
    Bump,
    /// Documentation only.
    Docs,
    /// Tests only.
    Tests,
    /// Any other change.
    Other,
}

/// What one head of a PR changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChangeFacts {
    /// The full oid of the head they were read at: facts of an older head admit nothing.
    pub head: String,
    /// What kind of change it is.
    pub kind: ChangeKind,
    /// The lines added.
    pub additions: u32,
    /// The lines removed.
    pub deletions: u32,
    /// GitHub's count of the changed files (`changedFiles`), also when the list was not read
    /// whole.
    pub files: u32,
    /// Every changed file was read (the list is as long as the PR's `changedFiles`).
    pub files_complete: bool,
    /// Every commit of the PR is the bot's, as GitHub signed it, and the whole list was read.
    pub bot_commits_only: bool,
    /// A bump's major version change; none when not a bump or not read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub major: Option<bool>,
    /// A bump's security fix; none when not a bump or not read. "No security fix" needs positive
    /// evidence (the maintainer's point 9(a), from Dependabot's real PRs): every commit is
    /// GitHub-signed for Dependabot and its message has an `update-type:
    /// version-update:semver-*` line, the body lacks the security footer "You can disable
    /// automated security fix PRs for this repo from the Security Alerts page.", and the PR has
    /// no security label. Anything else is a security fix, or unread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub security: Option<bool>,
    /// Which files a bump changes; none when it is no bump.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub bump_files: Option<BumpFiles>,
    /// A bump changes development dependencies only (Maven's test scope among them), from the
    /// bot's signed `dependency-type:` lines; none when not a bump, not every commit is the
    /// bot's, or a commit has no such line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub dev_dependencies: Option<bool>,
}

impl ChangeFacts {
    /// The changed lines, additions plus deletions: what the fast lane's size caps weigh.
    #[must_use]
    pub fn lines(&self) -> u32 {
        self.additions.saturating_add(self.deletions)
    }
}

/// Which files a bump changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BumpFiles {
    /// Lock files only.
    Lock,
    /// Manifests only (a Maven or Gradle bump has no lock file).
    Manifest,
    /// Manifests and lock files.
    ManifestAndLock,
}

/// The file names of a dependency bump, matched in any folder; `requirements*.txt` too
/// ([`is_lock_or_manifest`]). Some hold code that runs (scripts, build logic): only the rule that
/// every commit is the trusted bot's makes them safe to read by rule. A `.github/workflows` file
/// is not one: a workflow bump runs with the repository's secrets, so it gets a model read.
pub(crate) const LOCK_AND_MANIFEST_FILES: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "package.json",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "Gemfile",
    "Gemfile.lock",
    "go.mod",
    "go.sum",
    "pyproject.toml",
    "poetry.lock",
    "Pipfile",
    "Pipfile.lock",
    "composer.json",
    "composer.lock",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
];

/// The lock files of [`LOCK_AND_MANIFEST_FILES`]; every other name there is a manifest.
const LOCK_FILES: &[&str] = &[
    "Cargo.lock",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "Gemfile.lock",
    "go.sum",
    "poetry.lock",
    "Pipfile.lock",
    "composer.lock",
];

/// The key of a Dependabot commit trailer's line that names a dependency's kind
/// (`direct:production`, `direct:development`, `indirect`).
const DEPENDENCY_TYPE: &str = "dependency-type:";

/// The files an agent tool reads as its instructions (lower case): text that steers an agent
/// is no plain documentation, whatever its extension.
const AGENT_INSTRUCTION_FILES: &[&str] = &[
    "claude.md",
    "claude.local.md",
    "agents.md",
    "agents.override.md",
    "gemini.md",
    ".cursorrules",
];

/// The extensions of documentation (lower case).
const DOC_EXTENSIONS: &[&str] = &["md", "mdx", "rst", "adoc"];

/// The extensions of test source (lower case): a test folder also holds data, configuration and
/// actions, which are no tests.
const SOURCE_EXTENSIONS: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "mts", "cts", "py", "go", "rb", "java", "kt",
    "kts", "swift", "cs", "php", "scala", "ex", "exs", "c", "cc", "cpp", "h", "hpp",
];

/// The folder names (lower case) whose source files are tests.
const TEST_FOLDERS: &[&str] = &["test", "tests", "__tests__", "spec", "specs"];

/// The start of the line that ends a Dependabot security update's body ("… from the Security
/// Alerts page."); a version update never has it (Task 2 Step 3, about 400 PRs).
pub(crate) const SECURITY_FOOTER: &str = "You can disable automated security fix PRs for this repo";

/// The key of a Dependabot commit trailer's line that names an update's kind.
const UPDATE_TYPE: &str = "update-type:";

/// How GitHub says a PR changed one file (`PatchStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ChangeType {
    /// A new file.
    Added,
    /// A file removed.
    Deleted,
    /// A file changed in place.
    Modified,
    /// A file moved; its old path is not read, so it may come from anywhere.
    Renamed,
    /// A file copied from another; its source is not read.
    Copied,
    /// A file whose mode or type changed.
    Changed,
}

/// What one changed path is, for the change's kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum PathKind {
    /// Documentation only.
    Docs,
    /// A test's source.
    Tests,
    /// A lock or manifest file of [`LOCK_AND_MANIFEST_FILES`].
    LockOrManifest,
    /// Anything else.
    Other,
}

/// One file of a PR as GitHub lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    /// The path at the head.
    pub path: String,
    /// The lines added.
    pub additions: u32,
    /// The lines removed.
    pub deletions: u32,
    /// How it changed.
    pub change_type: ChangeType,
}

/// One commit of a PR as GitHub lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrCommit {
    /// The whole message, its trailer included.
    pub message: String,
    /// The login GitHub signed the commit for: the author's GitHub login, set only when the
    /// signature is valid and GitHub itself made it (`isValid`, `wasSignedByGitHub`, signer
    /// `web-flow`); none for any other commit.
    pub signed_by_github_for: Option<String>,
    /// The author's GitHub login, as GitHub links it; none when no user is linked.
    pub author_login: Option<String>,
}

/// What GitHub says a PR changes at one head: the read the change facts are made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrFiles {
    /// The full oid of the head the read saw.
    pub head: String,
    /// GitHub's count of the changed files (`changedFiles`).
    pub changed_files: u32,
    /// The files read.
    pub files: Vec<ChangedFile>,
    /// The commits read.
    pub commits: Vec<PrCommit>,
    /// The commit list was read whole (no next page).
    pub commits_complete: bool,
    /// The PR's description.
    pub body: String,
    /// The PR's labels.
    pub labels: Vec<String>,
}

/// What `path` is, changed as `change_type`. Strict, so a docs-only or tests-only change is
/// what it says: a rename or a copy is [`PathKind::Other`] (its source is not read); docs are
/// `.md`, `.mdx`, `.rst` and `.adoc` files outside any dot folder that no agent reads as its
/// instructions; tests need a test folder or a test name, and a source extension.
#[must_use]
pub(crate) fn kind_of_path(path: &str, change_type: ChangeType) -> PathKind {
    if matches!(change_type, ChangeType::Renamed | ChangeType::Copied) {
        return PathKind::Other;
    }
    let mut parts: Vec<&str> = path.split('/').collect();
    let name = parts.pop().unwrap_or_default();
    if name.is_empty() || parts.iter().any(|part| part.is_empty() || *part == "..") {
        return PathKind::Other;
    }
    if is_lock_or_manifest(name) {
        return PathKind::LockOrManifest;
    }
    let hidden = name.starts_with('.') || parts.iter().any(|part| part.starts_with('.'));
    if hidden {
        return PathKind::Other;
    }
    let lower = name.to_ascii_lowercase();
    let Some((stem, extension)) = lower.rsplit_once('.') else {
        return PathKind::Other;
    };
    if DOC_EXTENSIONS.contains(&extension) && !AGENT_INSTRUCTION_FILES.contains(&lower.as_str()) {
        return PathKind::Docs;
    }
    let in_a_test_folder = parts
        .iter()
        .any(|part| TEST_FOLDERS.contains(&part.to_ascii_lowercase().as_str()));
    if SOURCE_EXTENSIONS.contains(&extension) && (in_a_test_folder || is_test_name(stem)) {
        return PathKind::Tests;
    }
    PathKind::Other
}

/// Whether file name `name` is one of [`LOCK_AND_MANIFEST_FILES`], or `requirements*.txt`.
fn is_lock_or_manifest(name: &str) -> bool {
    LOCK_AND_MANIFEST_FILES.contains(&name)
        || (name.starts_with("requirements")
            && std::path::Path::new(name)
                .extension()
                .is_some_and(|extension| extension == "txt"))
}

/// Whether a file's lower-case `stem` names a test (`x_test`, `x.test`, `x.spec`, `test_x`).
fn is_test_name(stem: &str) -> bool {
    ["_test", ".test", "-test", "_spec", ".spec", "-spec"]
        .iter()
        .any(|end| stem.ends_with(end))
        || stem.starts_with("test_")
}

/// The change facts of `review`'s PR from `files`, a read at `files.head`. Facts of a head
/// that is not `review`'s admit nothing: every fact is unknown. Each fact holds only on what
/// was read whole (see [`ChangeFacts`]).
#[must_use]
pub(crate) fn change_facts(review: &RequestedReview, files: &PrFiles) -> ChangeFacts {
    let sum = |count: fn(&ChangedFile) -> u32| {
        files
            .files
            .iter()
            .fold(0_u32, |sum, file| sum.saturating_add(count(file)))
    };
    let unknown = ChangeFacts {
        head: files.head.clone(),
        kind: ChangeKind::Other,
        additions: sum(|file| file.additions),
        deletions: sum(|file| file.deletions),
        files: files.changed_files,
        files_complete: false,
        bot_commits_only: false,
        major: None,
        security: None,
        bump_files: None,
        dev_dependencies: None,
    };
    if files.head != review.head {
        return unknown;
    }
    let files_complete =
        usize::try_from(files.changed_files).is_ok_and(|count| count == files.files.len());
    let bot_commits_only = files.commits_complete
        && !files.commits.is_empty()
        && trusted_bot_login(review)
            .is_some_and(|bot| files.commits.iter().all(|commit| is_the_bots(commit, bot)));
    let kind = if files_complete {
        kind_of_files(&files.files)
    } else {
        ChangeKind::Other
    };
    let mut facts = ChangeFacts {
        kind,
        files_complete,
        bot_commits_only,
        ..unknown
    };
    if kind != ChangeKind::Bump {
        return facts;
    }
    facts.bump_files = Some(bump_files(&files.files));
    facts.dev_dependencies = bot_commits_only
        .then(|| development_only(&files.commits))
        .flatten();
    let updates = bot_commits_only
        .then(|| update_kinds(&files.commits))
        .flatten();
    facts.major = updates.as_ref().map(|majors| majors.contains(&true));
    let marked = files.body.contains(SECURITY_FOOTER)
        || files
            .labels
            .iter()
            .any(|label| label.to_ascii_lowercase().contains("security"));
    facts.security = if marked {
        Some(true)
    } else {
        updates.map(|_| false)
    };
    facts
}

/// Whether GitHub signed `commit` for `bot` and links its author to `bot` (each login with or
/// without `[bot]`).
fn is_the_bots(commit: &PrCommit, bot: &str) -> bool {
    let is_bot = |login: &Option<String>| {
        login
            .as_deref()
            .is_some_and(|login| login.strip_suffix("[bot]").unwrap_or(login) == bot)
    };
    is_bot(&commit.signed_by_github_for) && is_bot(&commit.author_login)
}

/// Which files bump `files` changes, each a lock or manifest file.
fn bump_files(files: &[ChangedFile]) -> BumpFiles {
    let is_lock = |file: &ChangedFile| {
        let name = file.path.rsplit('/').next().unwrap_or_default();
        LOCK_FILES.contains(&name)
    };
    match (files.iter().any(is_lock), files.iter().all(is_lock)) {
        (true, true) => BumpFiles::Lock,
        (true, false) => BumpFiles::ManifestAndLock,
        (false, _) => BumpFiles::Manifest,
    }
}

/// Whether every dependency of `commits` is a development one, from every commit's
/// `dependency-type:` lines; none when a commit has no such line.
fn development_only(commits: &[PrCommit]) -> Option<bool> {
    let mut development = true;
    for commit in commits {
        let mut lines = commit
            .message
            .lines()
            .filter_map(|line| line.trim().strip_prefix(DEPENDENCY_TYPE))
            .peekable();
        lines.peek()?;
        development &= lines.all(|value| value.trim().ends_with(":development"));
    }
    Some(development)
}

/// The kind of a change of `files`: a bump when every path is a lock or manifest file, docs or
/// tests when every path is, else other (also with no file).
fn kind_of_files(files: &[ChangedFile]) -> ChangeKind {
    let kinds: Vec<PathKind> = files
        .iter()
        .map(|file| kind_of_path(&file.path, file.change_type))
        .collect();
    let all = |kind: PathKind| !kinds.is_empty() && kinds.iter().all(|each| *each == kind);
    if all(PathKind::LockOrManifest) {
        ChangeKind::Bump
    } else if all(PathKind::Docs) {
        ChangeKind::Docs
    } else if all(PathKind::Tests) {
        ChangeKind::Tests
    } else {
        ChangeKind::Other
    }
}

/// Whether each update of `commits` is a major one, from every commit's `update-type:` lines;
/// none when a commit has no such line or one that is no `version-update:semver-*` (a security
/// update has none, so the kind is not read).
fn update_kinds(commits: &[PrCommit]) -> Option<Vec<bool>> {
    let mut majors = Vec::new();
    for commit in commits {
        let mut lines = commit
            .message
            .lines()
            .filter_map(|line| line.trim().strip_prefix(UPDATE_TYPE))
            .peekable();
        lines.peek()?;
        for value in lines {
            majors.push(match value.trim() {
                "version-update:semver-major" => true,
                "version-update:semver-minor" | "version-update:semver-patch" => false,
                _ => return None,
            });
        }
    }
    Some(majors)
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;
    use crate::domain::Item;

    const SAMPLE: &str = include_str!("../../../fixtures/samples/item-review-request.json");
    const HEAD: &str = "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5";

    /// A Dependabot version update's commit trailer, as GitHub signed it (Task 2 Step 3).
    fn trailer(update_types: &[&str]) -> String {
        let mut message =
            "Bump serde from 1.0.210 to 1.0.215\n\n---\nupdated-dependencies:\n".to_owned();
        for update_type in update_types {
            message.push_str("- dependency-name: serde\n  dependency-type: direct:production\n");
            let _ = writeln!(message, "  update-type: {update_type}");
        }
        message.push_str("...\n\nSigned-off-by: dependabot[bot] <support@github.com>\n");
        message
    }

    fn bot_commit(update_types: &[&str]) -> PrCommit {
        PrCommit {
            message: trailer(update_types),
            signed_by_github_for: Some("dependabot[bot]".to_owned()),
            author_login: Some("dependabot[bot]".to_owned()),
        }
    }

    fn file(path: &str) -> ChangedFile {
        ChangedFile {
            path: path.to_owned(),
            additions: 5,
            deletions: 2,
            change_type: ChangeType::Modified,
        }
    }

    /// The sample's request: Dependabot's PR at [`HEAD`].
    fn request() -> RequestedReview {
        let item: Item = serde_json::from_str(SAMPLE).unwrap();
        item.requested_review.unwrap()
    }

    /// Dependabot's patch bump of serde in Cargo.toml and Cargo.lock, read whole.
    fn bump() -> PrFiles {
        PrFiles {
            head: HEAD.to_owned(),
            changed_files: 2,
            files: vec![file("Cargo.toml"), file("Cargo.lock")],
            commits: vec![bot_commit(&["version-update:semver-patch"])],
            commits_complete: true,
            body: "Bumps [serde](https://github.com/serde-rs/serde) from 1.0.210 to 1.0.215."
                .to_owned(),
            labels: vec!["dependencies".to_owned(), "rust".to_owned()],
        }
    }

    #[test]
    fn a_lock_only_change_is_a_bump() {
        let facts = change_facts(&request(), &bump());
        assert_eq!(facts.kind, ChangeKind::Bump);
        assert_eq!(facts.head, HEAD);
        assert_eq!(facts.lines(), 14);
        assert!(facts.files_complete);
        assert!(facts.bot_commits_only);
        assert_eq!(facts.major, Some(false));
        assert_eq!(facts.security, Some(false));
    }

    /// A file list shorter than GitHub's count proves nothing of the files not read.
    #[test]
    fn a_short_file_list_is_not_complete() {
        let mut files = bump();
        files.changed_files = 3;
        let facts = change_facts(&request(), &files);
        assert!(!facts.files_complete);
        assert_eq!(facts.kind, ChangeKind::Other);
        assert_eq!(facts.security, None);
    }

    #[test]
    fn a_persons_commit_is_not_bot_commits_only() {
        let mut files = bump();
        files.commits.push(PrCommit {
            message: "Normalize Gemfile.lock checksums".to_owned(),
            signed_by_github_for: None,
            author_login: Some("teammate-a".to_owned()),
        });
        let facts = change_facts(&request(), &files);
        assert!(!facts.bot_commits_only);
        assert_eq!(facts.major, None);
        assert_eq!(facts.security, None);
    }

    /// A git author is a field anyone with push access can set: only GitHub's signature counts.
    #[test]
    fn a_commit_with_a_forged_bot_author_is_not_the_bots() {
        let mut files = bump();
        files.commits[0].signed_by_github_for = None;
        assert!(!change_facts(&request(), &files).bot_commits_only);

        let mut files = bump();
        files.commits[0].signed_by_github_for = Some("teammate-a".to_owned());
        assert!(!change_facts(&request(), &files).bot_commits_only);

        let mut files = bump();
        files.commits_complete = false;
        assert!(
            !change_facts(&request(), &files).bot_commits_only,
            "a commit list not read whole"
        );
    }

    /// The PR's title is a person's to edit; the kind comes from the bot's signed commit lines.
    #[test]
    fn an_edited_title_does_not_change_the_bump_kind() {
        let mut files = bump();
        files.commits[0].message = trailer(&["version-update:semver-patch"]).replacen(
            "Bump serde from 1.0.210 to 1.0.215",
            "Bump serde from 1.0.210 to 2.0.0 (major)",
            1,
        );
        assert_eq!(change_facts(&request(), &files).major, Some(false));

        files.commits[0].message = trailer(&["version-update:semver-major"]);
        assert_eq!(change_facts(&request(), &files).major, Some(true));
    }

    #[test]
    fn a_grouped_bump_reads_its_kind_from_the_commit_lines() {
        let mut files = bump();
        files.commits = vec![bot_commit(&[
            "version-update:semver-minor",
            "version-update:semver-patch",
        ])];
        let facts = change_facts(&request(), &files);
        assert_eq!(facts.major, Some(false));
        assert_eq!(facts.security, Some(false));

        files.commits = vec![bot_commit(&[
            "version-update:semver-patch",
            "version-update:semver-major",
        ])];
        assert_eq!(change_facts(&request(), &files).major, Some(true));
    }

    /// A security update's trailer has no `update-type:` line, and its body ends with the
    /// footer: neither is read as "no security fix".
    #[test]
    fn an_unread_security_state_is_none() {
        let mut files = bump();
        files.commits = vec![bot_commit(&[])];
        let facts = change_facts(&request(), &files);
        assert_eq!(facts.security, None);
        assert_eq!(facts.major, None);

        let mut files = bump();
        let _ = write!(
            files.body,
            "\n{SECURITY_FOOTER} from the [Security Alerts page](https://github.com/acme/api/network/alerts)."
        );
        assert_eq!(change_facts(&request(), &files).security, Some(true));

        let mut files = bump();
        files.labels.push("Security".to_owned());
        assert_eq!(change_facts(&request(), &files).security, Some(true));
    }

    /// No security label and no `update-type:` line: Dependabot adds no security label by
    /// default, so the label's absence is no evidence (ruling F21).
    #[test]
    fn a_missing_security_label_is_not_read_as_no_security_fix() {
        let mut files = bump();
        files.labels = vec!["dependencies".to_owned()];
        files.commits = vec![bot_commit(&[])];
        assert_eq!(change_facts(&request(), &files).security, None);
    }

    #[test]
    fn change_facts_for_an_older_head_trust_nothing() {
        let mut files = bump();
        files.head = "9e8d7c6b5a49382716059f8e7d6c5b4a39281706".to_owned();
        let facts = change_facts(&request(), &files);
        assert_eq!(facts.head, files.head);
        assert_eq!(facts.kind, ChangeKind::Other);
        assert!(!facts.files_complete);
        assert!(!facts.bot_commits_only);
        assert_eq!(facts.major, None);
        assert_eq!(facts.security, None);
    }

    #[test]
    fn every_lock_file_is_a_lock_or_manifest_file() {
        for name in LOCK_FILES {
            assert!(LOCK_AND_MANIFEST_FILES.contains(name), "{name}");
        }
    }

    #[test]
    fn requirements_txt_is_not_docs() {
        assert_eq!(
            kind_of_path("requirements.txt", ChangeType::Modified),
            PathKind::LockOrManifest
        );
        assert_eq!(
            kind_of_path("services/requirements-dev.txt", ChangeType::Modified),
            PathKind::LockOrManifest
        );
        assert_eq!(
            kind_of_path("notes.txt", ChangeType::Modified),
            PathKind::Other
        );
    }

    #[test]
    fn a_code_file_under_docs_is_not_docs() {
        assert_eq!(
            kind_of_path("docs/conf.py", ChangeType::Modified),
            PathKind::Other
        );
        assert_eq!(
            kind_of_path("docs/guide.md", ChangeType::Modified),
            PathKind::Docs
        );
    }

    /// Text that steers an agent is no plain documentation.
    #[test]
    fn an_agent_instruction_file_is_not_docs() {
        for path in [
            "CLAUDE.md",
            "engine/AGENTS.md",
            "GEMINI.md",
            ".cursorrules",
            "ui/claude.md",
        ] {
            assert_eq!(
                kind_of_path(path, ChangeType::Modified),
                PathKind::Other,
                "{path}"
            );
        }
    }

    /// An action runs with the repository's secrets, wherever it lies.
    #[test]
    fn an_action_under_a_test_folder_is_not_tests() {
        assert_eq!(
            kind_of_path("tests/action.yml", ChangeType::Modified),
            PathKind::Other
        );
        assert_eq!(
            kind_of_path(".github/actions/test/run_test.js", ChangeType::Modified),
            PathKind::Other
        );
        assert_eq!(
            kind_of_path("tests/api.rs", ChangeType::Modified),
            PathKind::Tests
        );
    }

    /// A rename's source is not read: it may move code out of anywhere.
    #[test]
    fn a_rename_into_docs_is_not_docs_only() {
        assert_eq!(
            kind_of_path("docs/build.md", ChangeType::Renamed),
            PathKind::Other
        );
        let mut files = bump();
        files.files = vec![
            file("README.md"),
            ChangedFile {
                change_type: ChangeType::Renamed,
                ..file("docs/old.md")
            },
        ];
        assert_eq!(change_facts(&request(), &files).kind, ChangeKind::Other);
        files.files[1].change_type = ChangeType::Added;
        assert_eq!(change_facts(&request(), &files).kind, ChangeKind::Docs);
    }

    /// The desk's lane row says which files a bump changes (board R.3).
    #[test]
    fn a_bump_says_which_files_it_changes() {
        let facts = change_facts(&request(), &bump());
        assert_eq!(facts.bump_files, Some(BumpFiles::ManifestAndLock));

        let mut files = bump();
        files.changed_files = 1;
        files.files = vec![file("Cargo.lock")];
        assert_eq!(
            change_facts(&request(), &files).bump_files,
            Some(BumpFiles::Lock)
        );

        files.files = vec![file("services/pom.xml")];
        assert_eq!(
            change_facts(&request(), &files).bump_files,
            Some(BumpFiles::Manifest)
        );
    }

    #[test]
    fn a_change_that_is_no_bump_has_no_bump_files() {
        let mut files = bump();
        files.files = vec![file("README.md"), file("docs/guide.md")];
        let facts = change_facts(&request(), &files);
        assert_eq!(facts.kind, ChangeKind::Docs);
        assert_eq!(facts.bump_files, None);
        assert_eq!(facts.dev_dependencies, None);
    }

    /// The desk's lane row says "+2 −2" and "3 files" (board R.3): the two counts apart, and
    /// GitHub's count of the files, also when the list was not read whole.
    #[test]
    fn the_facts_carry_additions_deletions_and_the_file_count() {
        let facts = change_facts(&request(), &bump());
        assert_eq!((facts.additions, facts.deletions, facts.files), (10, 4, 2));
        assert_eq!(facts.lines(), 14);

        let mut files = bump();
        files.changed_files = 3;
        assert_eq!(change_facts(&request(), &files).files, 3);
    }

    /// Dependabot's signed `dependency-type:` lines say whether a bump changes only development
    /// dependencies (Maven's test scope among them).
    #[test]
    fn a_development_bump_says_so() {
        assert_eq!(
            change_facts(&request(), &bump()).dev_dependencies,
            Some(false)
        );

        let mut files = bump();
        files.commits[0].message = trailer(&["version-update:semver-minor"])
            .replace("direct:production", "direct:development");
        assert_eq!(
            change_facts(&request(), &files).dev_dependencies,
            Some(true)
        );
    }

    /// Only GitHub's signature makes a commit's lines the bot's: a person's commit reads no
    /// dependency type.
    #[test]
    fn a_persons_commit_reads_no_dependency_type() {
        let mut files = bump();
        files.commits[0].signed_by_github_for = None;
        assert_eq!(change_facts(&request(), &files).dev_dependencies, None);

        let mut files = bump();
        files.commits[0].message =
            "Bump serde\n\nupdate-type: version-update:semver-patch\n".to_owned();
        assert_eq!(change_facts(&request(), &files).dev_dependencies, None);
    }

    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Case {
        path: String,
        change_type: ChangeType,
        kind: PathKind,
        why: String,
    }

    #[derive(serde::Deserialize)]
    struct Cases {
        cases: Vec<Case>,
    }

    #[test]
    fn the_change_kind_cases_hold() {
        let cases: Cases =
            serde_json::from_str(include_str!("../../../fixtures/change-kind-cases.json")).unwrap();
        assert!(cases.cases.len() >= 20);
        for case in cases.cases {
            assert_eq!(
                kind_of_path(&case.path, case.change_type),
                case.kind,
                "{} ({})",
                case.path,
                case.why
            );
        }
    }
}
