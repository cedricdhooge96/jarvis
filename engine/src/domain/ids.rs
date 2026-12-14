//! Identifiers and instants: validated newtypes, so a bare `String` never stands for one.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;
use ts_rs::TS;

/// Why an identifier or an instant was refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum IdError {
    /// An identifier must hold at least one character.
    #[error("a {kind} id must not be empty")]
    Empty {
        /// Which identifier: `item`, `question`, `inbox`, `batch` or `asset`.
        kind: &'static str,
    },
    /// An instant must read `YYYY-MM-DDTHH:MM:SS[.fff]Z`, the UTC form `Date.toISOString` writes.
    #[error("not a UTC ISO 8601 instant: {0:?}")]
    BadTimestamp(String),
    /// An asset id becomes a file name in `assets/`, so it must be a plain, portable one.
    #[error("not a usable asset id: {0:?}")]
    UnsafeAsset(String),
    /// A repository name reads `owner/name`, each half of ASCII letters, digits, `_`, `.` and `-`.
    #[error("not an owner/name repository: {0:?}")]
    BadRepo(String),
    /// A flow id is a built-in flow's (`feature`, `quick-fix`, `quick-task`, `research`,
    /// `brainstorm`) or a user flow's: `f` and 1 to 16 characters of `0-9a-z`.
    #[error("not a flow id: {0:?}")]
    BadFlow(String),
    /// An own step's id is `o` and 1 to 16 characters of `0-9a-z`.
    #[error("not an own step id: {0:?}")]
    BadOwnStep(String),
}

macro_rules! id_newtype {
    ($(#[$meta:meta])* $name:ident, $kind:literal) => {
        id_newtype!($(#[$meta])* $name, $kind, |_text: &str| Ok(()));
    };
    ($(#[$meta:meta])* $name:ident, $kind:literal, $check:expr) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, TS)]
        #[ts(export, type = "string")]
        pub struct $name(String);

        impl $name {
            /// Wraps `text`.
            ///
            /// # Errors
            /// [`IdError::Empty`] when `text` is empty; for an [`AssetId`],
            /// [`IdError::UnsafeAsset`] when it is not a plain, portable file name.
            pub fn new(text: impl Into<String>) -> Result<Self, IdError> {
                let text = text.into();
                if text.is_empty() {
                    return Err(IdError::Empty { kind: $kind });
                }
                let check: fn(&str) -> Result<(), IdError> = $check;
                check(&text)?;
                Ok(Self(text))
            }

            /// The identifier as text.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                Self::new(String::deserialize(deserializer)?).map_err(D::Error::custom)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

id_newtype!(
    /// The key of an Item: `<owner>-<repo>-<n>`, or `<owner>-<repo>-req-<k>` for a request-born one.
    ItemId,
    "item"
);
/// The UTF-16 units of a draft item's title its id keeps, as `rowsOf`'s `title.slice(0, 20)`.
const DRAFT_TITLE_UNITS: usize = 20;

impl ItemId {
    /// The id of a board Item that is an issue: `<owner>-<name>-<n>`, as `rowsOf` writes it.
    #[must_use]
    pub fn of_issue(repo: &RepoName, number: u32) -> Self {
        Self(format!("{}-{number}", repo.as_str().replacen('/', "-", 1)))
    }

    /// The id of request-born Item `req-<k>` of `repo`: `<owner>-<name>-req-<k>`.
    #[must_use]
    pub(crate) fn of_request(repo: &RepoName, k: u32) -> Self {
        Self(format!("{}-req-{k}", repo.as_str().replacen('/', "-", 1)))
    }

    /// The `<k>` of this id when it is request-born Item `req-<k>` of `repo` (ASCII case
    /// ignored, as `repo` is), `<k>` all digits.
    #[must_use]
    pub(crate) fn request_of(&self, repo: &RepoName) -> Option<u32> {
        let prefix = format!("{}-req-", repo.as_str().replacen('/', "-", 1));
        let k = self
            .0
            .get(..prefix.len())
            .filter(|head| head.eq_ignore_ascii_case(&prefix))
            .and_then(|_| self.0.get(prefix.len()..))?;
        if k.is_empty() || !k.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        k.parse().ok()
    }

    /// The id of a board Item that is no issue (a draft, or a pull request on the board):
    /// `draft-` and the title's first 20 UTF-16 units, each run of non-word characters one
    /// `-` (`rowsOf`: `title.slice(0, 20).replace(/\W+/g, "-")`). A surrogate pair the cut
    /// splits leaves a lone surrogate in JS, a non-word character, so it counts as one here.
    #[must_use]
    pub(crate) fn of_draft(title: &str) -> Self {
        let mut id = String::from("draft-");
        let mut units = 0;
        let mut in_run = false;
        for c in title.chars() {
            if units >= DRAFT_TITLE_UNITS {
                break;
            }
            units += c.len_utf16();
            let is_word = c.is_ascii_alphanumeric() || c == '_';
            if is_word && units <= DRAFT_TITLE_UNITS {
                id.push(c);
                in_run = false;
            } else if !in_run {
                id.push('-');
                in_run = true;
            }
        }
        Self(id)
    }
}

id_newtype!(
    /// The key of a Question: `<item id>-<k>`; without an item `run-<k>` or
    /// `repo-<owner>-<name>-<k>`; a merge ask `merge-<item id>-<head12>`, a "Part of" ask
    /// `part-of-<item id>-<p>`.
    QuestionId,
    "question"
);
impl QuestionId {
    /// `<prefix>-<k>`: the `k`th Question of an Item (`prefix` its id) or of the Run
    /// (`run`). Never empty, so it needs no check.
    #[must_use]
    pub(crate) fn numbered(prefix: &str, k: u64) -> Self {
        Self(format!("{prefix}-{k}"))
    }

    /// `setup-<owner>--<name>`: the one setup card of `repo` (`setup_card`), asked again under
    /// the same id (its `askedAt` tells the askings apart). The `/` is `--`, which no GitHub
    /// owner holds, so two repositories never share an id (Ruling R14). Never empty, so it
    /// needs no check.
    #[must_use]
    pub(crate) fn of_setup(repo: &RepoName) -> Self {
        Self(format!("setup-{}", repo.as_str().replace('/', "--")))
    }

    /// `test-data`: the one test data card of a store a debug engine's `--seed` wrote (issue
    /// #15, `seeded`). Never empty.
    #[must_use]
    pub(crate) fn of_test_data() -> Self {
        Self(super::seeded::CARD.to_owned())
    }

    /// `flowfile-<owner>--<name>`: the one flow file card of `repo` (P4 Task 11, board 3.8),
    /// asked again under the same id for a newer blob. Never empty.
    #[must_use]
    pub(crate) fn of_flow_file(repo: &RepoName) -> Self {
        Self(format!("flowfile-{}", repo.as_str().replace('/', "--")))
    }

    /// `deep-qa-<item>`: the key of the automated QA run of a review item's deep review (Task
    /// 17d), which asks no Question: the run's order carries a Question id. Never empty.
    #[must_use]
    pub(crate) fn of_deep_qa(item: &ItemId) -> Self {
        Self(format!("deep-qa-{item}"))
    }

    /// `<request>-draft`: the one issue draft of the `request` doc (`issue_draft`, board 4.2),
    /// asked again under the same id after a refused create (its `askedAt` tells the askings
    /// apart). Never empty, so it needs no check.
    #[must_use]
    pub(crate) fn of_draft(request: &InboxId) -> Self {
        Self(format!("{request}-draft"))
    }

    /// `take-over-<item>-draft`: the one issue draft card of taken-over review item `item`
    /// (the Review desk, Task 18c), the draft of [`InboxId::of_take_over`], so the HUD's
    /// `issueDraft` doc, which names the card's `request`, finds it as a request's. Never empty.
    #[must_use]
    pub(crate) fn of_take_over_draft(item: &ItemId) -> Self {
        Self::of_draft(&InboxId::of_take_over(item))
    }

    /// The id of Item `item`'s REPORT card (P4 Task 7): `<item>-report`, asked again under the
    /// same id after each write's result (Ruling R23; its `askedAt` tells the askings apart).
    #[must_use]
    pub(crate) fn of_report(item: &ItemId) -> Self {
        Self(format!("{item}-report"))
    }

    /// The id of Item `item`'s DESIGN card (P4 Task 8): `<item>-design`, asked again under the
    /// same id after a Make issues that did not make every part (its `askedAt` tells the
    /// askings apart).
    #[must_use]
    pub(crate) fn of_design(item: &ItemId) -> Self {
        Self(format!("{item}-design"))
    }

    /// The id of review item `item`'s Review card at a head whose first 12 characters are
    /// `head12` (the Review desk, Task 11): `review-<item>-<head12>`. A new head is a new card;
    /// a card asked again at the same head keeps the id, and its `askedAt` tells the askings
    /// apart.
    #[must_use]
    pub(crate) fn of_review(item: &ItemId, head12: &str) -> Self {
        Self(format!("review-{item}-{head12}"))
    }

    /// The `<k>` of this id when it is `<prefix>-<k>`, `<k>` all digits.
    #[must_use]
    pub(crate) fn number_of(&self, prefix: &str) -> Option<u64> {
        let k = self.0.strip_prefix(prefix)?.strip_prefix('-')?;
        if k.is_empty() || !k.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        k.parse().ok()
    }
}

id_newtype!(
    /// The key of an inbox doc: `<ms>-<kind>-<tag>`, so the keys sort by time.
    InboxId,
    "inbox"
);

impl InboxId {
    /// `<request>-create`: the `issueDraft` doc Jarvis writes for a create at once (step 1, P4
    /// Task 6). Never empty, so it needs no check, and never the request's own id.
    #[must_use]
    pub(crate) fn of_create(request: &InboxId) -> Self {
        Self(format!("{request}-create"))
    }

    /// `take-over-<item>`: the `request` a taken-over review item's issue draft card names
    /// (Task 18c). No doc has it: a doc's id starts with its time's digits, so it never meets
    /// one. Never empty.
    #[must_use]
    pub(crate) fn of_take_over(item: &ItemId) -> Self {
        Self(format!("{}{item}", super::issue_draft::TAKE_OVER_PREFIX))
    }
}
id_newtype!(
    /// The id of one Batch: `run` for the batch a store of schema 7 held, `b<k>` for a new one
    /// (`workspace.batchIds`), never reused, so a result that names another batch is stale. It
    /// is also the prefix of the batch's start cards' ids (`run-<k>`, `b2-<k>`).
    BatchId,
    "batch"
);

impl BatchId {
    /// The id of the batch a store of schema 7 held, its Run.
    pub(crate) const MIGRATED: &'static str = "run";

    /// The id of the loose group's task and stand-in batch (`batch_view`): never a stored
    /// batch's, and not of a batch's form ([`Self::is_batch_form`]).
    pub(crate) const LOOSE: &'static str = "loose";

    /// The loose group's id, [`Self::LOOSE`].
    #[must_use]
    pub(crate) fn loose() -> Self {
        Self(Self::LOOSE.to_owned())
    }

    /// Whether this is the loose group's id.
    #[must_use]
    pub(crate) fn is_loose(&self) -> bool {
        self.0 == Self::LOOSE
    }

    /// The id the workspace's executor sends its results under (Ruling R18): the task that
    /// performs every Item's work and every work of no Item. Never a stored batch's, nor of a
    /// batch's form; no view is its own, so an Item's result is decided on the Item's view and a
    /// workspace's result on the first open view.
    pub(crate) const WORKSPACE: &'static str = "workspace";

    /// The executor's id, [`Self::WORKSPACE`].
    #[must_use]
    pub(crate) fn workspace() -> Self {
        Self(Self::WORKSPACE.to_owned())
    }

    /// Whether this is the executor's id.
    #[must_use]
    pub(crate) fn is_workspace(&self) -> bool {
        self.0 == Self::WORKSPACE
    }

    /// The id `b<k>` of the `k`th new batch.
    #[must_use]
    pub(crate) fn of_counter(k: u64) -> Self {
        Self(format!("b{k}"))
    }

    /// Whether `prefix` is a batch id's form: `run`, or `b` and digits. No Item id has it (each
    /// holds a `-`), so a Question id `<prefix>-<k>` with it is a batch's.
    #[must_use]
    pub(crate) fn is_batch_form(prefix: &str) -> bool {
        prefix == Self::MIGRATED
            || prefix.strip_prefix('b').is_some_and(|digits| {
                !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
            })
    }
}
id_newtype!(
    /// The id of a Flow (user-flow P4): a built-in flow's (`feature`, `quick-fix`,
    /// `quick-task`, `research`, `brainstorm`, `review-request`) or a user flow's: `f` and 1 to 16 characters of
    /// `0-9a-z`, minted once by the HUD at + New flow (`f` and 12 random characters) and never
    /// changed (Ruling R32; an old `f<k>` stays valid), so the same id is the same flow in every
    /// layer.
    FlowId,
    "flow",
    check_flow_id
);

impl FlowId {
    /// The built-in flows' ids, in the order the builder lists them.
    pub const BUILT_IN: [&'static str; 6] = [
        "feature",
        "quick-fix",
        "quick-task",
        "research",
        "brainstorm",
        super::flow::REVIEW_REQUEST_FLOW,
    ];

    /// Review request: the flow every review item takes, and only a review item (the Review
    /// desk).
    #[must_use]
    pub fn review_request() -> Self {
        Self(super::flow::REVIEW_REQUEST_FLOW.to_owned())
    }

    /// Feature: the flow every Item takes until a proposal says otherwise.
    #[must_use]
    pub fn feature() -> Self {
        Self("feature".to_owned())
    }

    /// Research (D5: today's hand-off).
    #[must_use]
    pub fn research() -> Self {
        Self("research".to_owned())
    }

    /// Quick fix: the flow the rating proposes for a small, clear Item (D4).
    #[must_use]
    pub fn quick_fix() -> Self {
        Self("quick-fix".to_owned())
    }

    /// Quick task: the user's own words, no issue, its own branch and a new PR (§10 rule 12).
    #[cfg(test)]
    #[must_use]
    pub fn quick_task() -> Self {
        Self("quick-task".to_owned())
    }

    /// Brainstorm.
    #[must_use]
    pub fn brainstorm() -> Self {
        Self("brainstorm".to_owned())
    }

    /// Whether this is a built-in flow's id.
    #[must_use]
    pub fn is_built_in(&self) -> bool {
        Self::BUILT_IN.contains(&self.0.as_str())
    }
}

id_newtype!(
    /// The stable id of an own step (D14, Ruling R33): `o` and 1 to 16 characters of `0-9a-z`,
    /// given once by the HUD when the step is made (`o` and 12 random characters; an old
    /// `o<k>` stays valid), so its done mark, its history and a RETRY's new read name the same
    /// step after a move, and the file's and the local own steps merge by id.
    OwnStepId,
    "own step",
    check_own_step_id
);

/// The longest tail of a user flow's or an own step's id (Rulings R32, R33).
const ID_TAIL: usize = 16;

/// `<letter>` followed by 1 to [`ID_TAIL`] characters of `0-9a-z`.
fn minted_form(text: &str, letter: char) -> bool {
    text.strip_prefix(letter).is_some_and(|tail| {
        (1..=ID_TAIL).contains(&tail.len())
            && tail
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte.is_ascii_lowercase())
    })
}

fn check_flow_id(text: &str) -> Result<(), IdError> {
    if FlowId::BUILT_IN.contains(&text) || minted_form(text, 'f') {
        Ok(())
    } else {
        Err(IdError::BadFlow(text.to_owned()))
    }
}

fn check_own_step_id(text: &str) -> Result<(), IdError> {
    if minted_form(text, 'o') {
        Ok(())
    } else {
        Err(IdError::BadOwnStep(text.to_owned()))
    }
}

id_newtype!(
    /// The id of an attachment's bytes in the asset store. It is their file name in
    /// `assets/`, so it is a plain, portable one: no `/`, `\\`, `:`, `..` or control
    /// character, no leading `.`, and no Windows device name such as `CON` or `nul.txt`.
    AssetId,
    "asset",
    check_asset_file_name
);

/// The names Windows reserves for devices, whatever the case or extension.
const WINDOWS_DEVICES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// An asset id is a file name inside `assets/` on Linux, macOS and Windows: no `/`, `\`,
/// `:`, `..` or control character, no leading `.`, and no Windows device name (`CON`,
/// `nul.txt`, …).
fn check_asset_file_name(text: &str) -> Result<(), IdError> {
    let leaves_the_folder = text.starts_with('.')
        || text.contains("..")
        || text
            .chars()
            .any(|c| matches!(c, '/' | '\\' | ':') || c.is_control());
    let stem = text.split('.').next().unwrap_or(text);
    let a_device = WINDOWS_DEVICES
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device));
    if leaves_the_folder || a_device {
        return Err(IdError::UnsafeAsset(text.to_owned()));
    }
    Ok(())
}

/// A GitHub node id the engine's writes take (`PR_…`, `PRRT_…`, `I_…`, `U_…`): engine-only, so
/// no TS export. One type per kind, so a thread's id cannot reach `mergePullRequest`.
macro_rules! node_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            /// Wraps the node id GitHub answered.
            #[must_use]
            pub fn new(id: impl Into<String>) -> Self {
                Self(id.into())
            }

            /// The node id, for a GraphQL `variables` value.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

node_id!(
    /// A pull request's node id: `mergePullRequest`'s and `requestReviews`' `pullRequestId`.
    PrNodeId
);
node_id!(
    /// A review thread's node id: `resolveReviewThread`'s `threadId`.
    ThreadId
);
node_id!(
    /// An issue's node id: `closeIssue`'s `issueId`.
    IssueNodeId
);
node_id!(
    /// A person's or a bot's node id: `requestReviews`' `userIds` and `botIds`.
    ReviewerId
);
node_id!(
    /// A branch's ref node id: `deleteRef`'s `refId` (user-flow P2 Task 9).
    RefNodeId
);

/// A GitHub repository, `owner/name`, as a clone's `origin` remote names it.
///
/// It keeps the text as written (`Globex/jarvis-hud` stays so), and two names are equal
/// when they differ only in ASCII case, as GitHub and the clone scan compare them.
#[derive(Debug, Clone, TS)]
#[ts(export, type = "string")]
pub struct RepoName(String);

impl RepoName {
    /// Wraps `text`.
    ///
    /// # Errors
    /// [`IdError::BadRepo`] when `text` is not `owner/name`, each half one or more ASCII
    /// letters, digits, `_`, `.` or `-` (the characters the clone scan reads from a remote url),
    /// and neither half `.` or `..`: a path built from the name would leave its folder (Ruling
    /// T2).
    pub fn new(text: impl Into<String>) -> Result<Self, IdError> {
        let text = text.into();
        let half = |part: &str| {
            !matches!(part, "" | "." | "..")
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        };
        match text.split_once('/') {
            Some((owner, name)) if half(owner) && half(name) => Ok(Self(text)),
            _ => Err(IdError::BadRepo(text)),
        }
    }

    /// The name as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The `name` half of `owner/name`, as written.
    #[must_use]
    pub(crate) fn name(&self) -> &str {
        self.0
            .split_once('/')
            .map_or(self.as_str(), |(_, name)| name)
    }
}

impl PartialEq for RepoName {
    fn eq(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(&other.0)
    }
}

impl Eq for RepoName {}

impl Hash for RepoName {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for byte in self.0.bytes() {
            state.write_u8(byte.to_ascii_lowercase());
        }
    }
}

impl PartialOrd for RepoName {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Ordered as `Eq` compares: ignoring ASCII case, so a map keyed by name holds a repository once.
impl Ord for RepoName {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0
            .bytes()
            .map(|b| b.to_ascii_lowercase())
            .cmp(other.0.bytes().map(|b| b.to_ascii_lowercase()))
    }
}

impl Serialize for RepoName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for RepoName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}

impl fmt::Display for RepoName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// An instant in UTC, kept as the text the writer produced.
///
/// The text is never reformatted (`…:00Z` and `…:00.000Z` both occur), so a document
/// serializes back to the bytes it came from. Ordering uses the instant, not the text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, TS)]
#[ts(export, type = "string")]
pub struct Timestamp {
    text: String,
    millis: i64,
}

impl Timestamp {
    /// Parses `text`.
    ///
    /// # Errors
    /// [`IdError::BadTimestamp`] when `text` is not `YYYY-MM-DDTHH:MM:SS[.f…]Z` for a real date.
    pub fn new(text: impl Into<String>) -> Result<Self, IdError> {
        let text = text.into();
        match parse_millis(&text) {
            Some(millis) => Ok(Self { text, millis }),
            None => Err(IdError::BadTimestamp(text)),
        }
    }

    /// The instant `millis` after the Unix epoch, in the form `Date.toISOString` writes
    /// (`YYYY-MM-DDTHH:MM:SS.fffZ`). Instants before 1970 or after 9999 are clamped to those
    /// years, so the result always reads back.
    #[must_use]
    pub fn from_epoch_millis(millis: i64) -> Self {
        let millis = millis.clamp(0, LAST_MILLIS);
        Self {
            text: format_millis(millis),
            millis,
        }
    }

    /// Milliseconds since the Unix epoch.
    #[must_use]
    pub fn epoch_millis(&self) -> i64 {
        self.millis
    }

    /// The instant as the text it was written in.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl PartialOrd for Timestamp {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Timestamp {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.millis
            .cmp(&other.millis)
            .then_with(|| self.text.cmp(&other.text))
    }
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text)
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}

fn parse_millis(text: &str) -> Option<i64> {
    let (date_time, fraction) = match text.strip_suffix('Z')?.split_once('.') {
        Some((head, fraction)) => (head, Some(fraction)),
        None => (text.strip_suffix('Z')?, None),
    };
    let (date, time) = date_time.split_once('T')?;
    let mut date = date.split('-');
    let (year, month, day) = (
        digits(date.next()?, 4)?,
        digits(date.next()?, 2)?,
        digits(date.next()?, 2)?,
    );
    let mut time = time.split(':');
    let (hour, minute, second) = (
        digits(time.next()?, 2)?,
        digits(time.next()?, 2)?,
        digits(time.next()?, 2)?,
    );
    if date.next().is_some() || time.next().is_some() {
        return None;
    }
    if !(1..=12).contains(&month)
        || day < 1
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let millis_of_fraction = match fraction {
        None => 0,
        Some(digits_text) => {
            if digits_text.is_empty() || !digits_text.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let first_three: String = digits_text.chars().chain("00".chars()).take(3).collect();
            digits(&first_three, 3)?
        }
    };
    let seconds = days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second;
    Some(seconds * 1_000 + millis_of_fraction)
}

/// `text` as a number when it is exactly `width` ASCII digits.
fn digits(text: &str, width: usize) -> Option<i64> {
    if text.len() == width && text.bytes().all(|b| b.is_ascii_digit()) {
        text.parse().ok()
    } else {
        None
    }
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `9999-12-31T23:59:59.999Z`, the last instant the four-digit year can write.
const LAST_MILLIS: i64 = 253_402_300_799_999;

/// `YYYY-MM-DDTHH:MM:SS.fffZ`, the form `Date.toISOString` writes.
fn format_millis(millis: i64) -> String {
    let days = millis.div_euclid(86_400_000);
    let of_day = millis.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let (hour, minute, second, fraction) = (
        of_day / 3_600_000,
        of_day / 60_000 % 60,
        of_day / 1_000 % 60,
        of_day % 1_000,
    );
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{fraction:03}Z")
}

/// The civil date of a day count since 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Days from 1970-01-01 to the given date in the proleptic Gregorian calendar.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{AssetId, BatchId, IdError, ItemId, QuestionId, RepoName, Timestamp};

    /// A stored review item names the Review request flow (the Review desk), a built-in flow;
    /// any other unknown word is still no flow id.
    #[test]
    fn the_review_request_flow_id_is_a_flow_id() {
        let id = super::FlowId::new("review-request").unwrap();
        assert_eq!(id, super::FlowId::review_request());
        assert!(id.is_built_in());
        assert!(super::FlowId::new("review").is_err());
    }

    #[test]
    fn asset_id_accepts_a_plain_file_name() {
        for good in [
            "a-1",
            "big",
            "résumé-📎",
            "a.pdf",
            "console",
            "com10",
            "lpt0",
            "nul-1",
        ] {
            assert!(AssetId::new(good).is_ok(), "{good:?}");
        }
    }

    #[test]
    fn asset_id_refuses_what_leaves_the_assets_folder() {
        for bad in [
            "../x",
            "a/b",
            "a\\b",
            "..",
            "a..b",
            ".hidden",
            "/etc/passwd",
            "c:x",
            "a\u{0}b",
            "tab\there",
        ] {
            assert!(
                matches!(AssetId::new(bad), Err(IdError::UnsafeAsset(_))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn asset_id_refuses_windows_reserved_names_with_or_without_extension() {
        for bad in [
            "CON",
            "con",
            "Prn",
            "AUX",
            "nul",
            "COM1",
            "com9",
            "LPT1",
            "lpt9",
            "CON.txt",
            "nul.tar.gz",
            "Com3.pdf",
        ] {
            assert!(
                matches!(AssetId::new(bad), Err(IdError::UnsafeAsset(_))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn asset_id_refuses_a_bad_name_through_serde() {
        assert!(serde_json::from_str::<AssetId>("\"../store.json\"").is_err());
    }

    #[test]
    fn question_id_rejects_empty() {
        assert!(QuestionId::new("").is_err());
        assert!(serde_json::from_str::<QuestionId>("\"\"").is_err());
    }

    /// The ids `rowsOf` gives, pinned with node: `draft-${title.slice(0, 20).replace(/\W+/g, "-")}`.
    #[test]
    fn a_draft_item_id_keeps_twenty_utf16_units_of_its_title_with_dashes() {
        for (title, id) in [
            ("Sketch the onboarding flow", "draft-Sketch-the-onboardin"),
            ("", "draft-"),
            ("résumé: the café plan", "draft-r-sum-the-caf-pla"),
            ("nineteen chars here😀 tail", "draft-nineteen-chars-here-"),
            ("a😀b", "draft-a-b"),
            ("  lead and trail  ", "draft--lead-and-trail-"),
            ("exactly_twenty_chars", "draft-exactly_twenty_chars"),
            ("snake_case & co.", "draft-snake_case-co-"),
        ] {
            assert_eq!(ItemId::of_draft(title).as_str(), id, "{title:?}");
        }
    }

    #[test]
    fn an_issue_item_id_is_owner_name_number() {
        let repo = RepoName::new("Globex/jarvis-hud").unwrap();
        assert_eq!(ItemId::of_issue(&repo, 12).as_str(), "Globex-jarvis-hud-12");
    }

    #[test]
    fn repo_names_order_ignoring_ascii_case() {
        let names = ["globex/b", "Acme/z", "acme/A", "ACME/b"].map(|n| RepoName::new(n).unwrap());
        let mut sorted = names.to_vec();
        sorted.sort();
        let texts: Vec<&str> = sorted.iter().map(RepoName::as_str).collect();
        assert_eq!(texts, ["acme/A", "ACME/b", "Acme/z", "globex/b"]);
    }

    #[test]
    fn repo_names_equal_whatever_their_ascii_case_and_keep_their_text() {
        let written = RepoName::new("Globex/Jarvis-HUD").unwrap();
        let lower = RepoName::new("globex/jarvis-hud").unwrap();
        assert_eq!(written, lower);
        assert_eq!(written.as_str(), "Globex/Jarvis-HUD");
        assert_ne!(lower, RepoName::new("globex/jarvis-hub").unwrap());
        assert_eq!(HashSet::from([written, lower]).len(), 1);
    }

    #[test]
    fn repo_name_refuses_what_is_not_owner_slash_name() {
        for bad in [
            "",
            "acme",
            "acme/",
            "/demo",
            "acme/demo/x",
            "acme demo/x",
            "acme/dé",
        ] {
            assert!(
                matches!(RepoName::new(bad), Err(IdError::BadRepo(_))),
                "{bad:?}"
            );
        }
        assert!(serde_json::from_str::<RepoName>("\"acme\"").is_err());
        assert!(serde_json::from_str::<RepoName>("\"acme/my.repo\"").is_ok());
    }

    /// A clone's path or a rating's folder is built from the name: a `.` or `..` half would
    /// leave the folder it names (Ruling T2). A dot inside a half stays a name.
    #[test]
    fn a_repo_name_with_a_dot_or_dot_dot_half_is_refused() {
        for bad in ["acme/.", "acme/..", "./demo", "../demo", "../..", "./."] {
            assert!(
                matches!(RepoName::new(bad), Err(IdError::BadRepo(_))),
                "{bad:?}"
            );
        }
        for good in [
            "acme/.git",
            "acme/..x",
            "acme/my.repo",
            "a.b/c..d",
            "acme/...",
        ] {
            assert!(RepoName::new(good).is_ok(), "{good:?}");
        }
    }

    #[test]
    fn timestamp_keeps_its_exact_text() {
        for text in ["2026-10-28T09:30:00Z", "2026-10-30T11:50:00.000Z"] {
            let stamp = Timestamp::new(text).unwrap();
            assert_eq!(serde_json::to_value(&stamp).unwrap(), text);
        }
    }

    #[test]
    fn timestamp_orders_by_instant_not_by_text() {
        let whole = Timestamp::new("2026-10-28T09:30:00Z").unwrap();
        let later = Timestamp::new("2026-10-28T09:30:00.500Z").unwrap();
        assert!(whole < later);
        assert_eq!(whole.epoch_millis(), 1_793_179_800_000);
    }

    #[test]
    fn timestamp_rejects_what_is_not_utc_iso() {
        for text in [
            "",
            "yesterday",
            "2026-10-28 09:30:00Z",
            "2026-10-28T09:30:00+02:00",
            "2026-13-01T00:00:00Z",
            "2026-02-30T00:00:00Z",
        ] {
            assert!(Timestamp::new(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_batch_id_is_run_or_b_and_digits() {
        assert_eq!(BatchId::of_counter(2).as_str(), "b2");
        for prefix in ["run", "b2", "b17"] {
            assert!(BatchId::is_batch_form(prefix), "{prefix}");
        }
        for prefix in ["b", "bx", "acme-demo-13", "runs", "b2-1"] {
            assert!(!BatchId::is_batch_form(prefix), "{prefix}");
        }
    }

    #[test]
    fn an_instant_formats_as_iso_and_reads_back() {
        for (millis, iso) in [
            (0, "1970-01-01T00:00:00.000Z"),
            (1_793_354_400_123, "2026-10-30T10:00:00.123Z"),
            (1_709_251_199_999, "2024-02-29T23:59:59.999Z"),
        ] {
            let stamp = Timestamp::from_epoch_millis(millis);
            assert_eq!(stamp.as_str(), iso);
            assert_eq!(stamp.epoch_millis(), millis);
        }
    }

    #[test]
    fn an_instant_past_year_9999_is_clamped_and_reads_back() {
        let stamp = Timestamp::from_epoch_millis(i64::MAX);
        assert_eq!(stamp.as_str(), "9999-12-31T23:59:59.999Z");
        assert_eq!(Timestamp::new(stamp.as_str()).unwrap(), stamp);
    }
}
