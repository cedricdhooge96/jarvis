//! The Workspace: always on, it holds the Batches (each a Source watched from its start to its
//! end), the loose work's start, the usage, the pause and the ids every batch shares.
//!
//! A list or an epic ends by itself (`done`, P3 Task 6, `batch_report`); each batch marks the
//! usage readings it saw while open (`Batch.usageMarks`) for its report.
//!
//! The workspace also says when the first launch ended (`setupPassed`, user-flow P5, D1).
//!
//! The Reviews batch (the Review desk) is one at a time and fixed at `newItems: ask`: its
//! refusals are [`reviews_batch_refusal`], which the actor answers `invalid`.
//!
//! Any number of batches are open at once (user-flow P3 Task 3). The rules of one batch run on
//! its view (`batch_view`), whose workspace holds that one batch: there [`Workspace::live`] is
//! it.

use std::collections::{BTreeMap, BTreeSet};

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Number;
use ts_rs::TS;

use super::board::{ASSIGNED_TO_ME, assignee_words};
use super::ids::{BatchId, ItemId, Timestamp};

/// Where a Batch is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum BatchState {
    /// The batch reads its source and rates its Items.
    Booting,
    /// Jarvis follows the batch's Items.
    Open,
    /// Every Item of the batch ended.
    Done,
    /// The batch ended: the user closed it, or its start card's No.
    Closed,
}

impl BatchState {
    /// Whether a batch in this state still runs: booting or open.
    #[must_use]
    pub fn is_live(self) -> bool {
        matches!(self, Self::Booting | Self::Open)
    }
}

/// What a batch does with a new Item its source names after the first start card.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum NewItems {
    /// A start card asks first.
    #[default]
    Ask,
    /// It starts once rated.
    Start,
}

/// A project's iteration: a title, or the number older runs wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(untagged)]
#[ts(export)]
pub enum Iteration {
    /// A number such as `3`.
    Number(u32),
    /// An iteration title such as `Sprint 12`.
    Title(String),
}

/// What a Batch covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "lowercase")]
#[ts(export)]
pub enum Source {
    /// A project's current iteration (`query` holds `iteration:@current assignee:@me`).
    Iteration {
        /// `owner/number`.
        project: String,
        /// The board filter.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        query: Option<String>,
        /// A saved view of the project, by its number.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        view: Option<u32>,
    },
    /// An epic and its sub-issues.
    Epic {
        /// `owner/repo#n`.
        #[serde(rename = "ref")]
        reference: String,
    },
    /// A repository's open issues with a label, a milestone or a search.
    Label {
        /// `owner/repo`.
        repo: String,
        /// Only issues with this label.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        label: Option<String>,
        /// Only issues of this milestone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        milestone: Option<String>,
        /// A free-text search.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        search: Option<String>,
    },
    /// A saved view of a project.
    View {
        /// `owner/number`.
        project: String,
        /// The view, by its number.
        view: u32,
        /// The board filter.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        query: Option<String>,
    },
    /// An explicit list of issues.
    List {
        /// Each `owner/repo#n`.
        refs: Vec<String>,
    },
    /// The open PRs that request the user's review (the Review desk): one such batch at a time,
    /// fixed at `newItems: ask` ([`reviews_batch_refusal`]). It has no fields, so the wire form
    /// is `{"type": "reviews"}`.
    Reviews {},
}

impl Source {
    /// A project source's project, filter and view: an iteration or a view; none for the others.
    #[must_use]
    pub fn project(&self) -> Option<(&str, Option<&str>, Option<u32>)> {
        match self {
            Self::Iteration {
                project,
                query,
                view,
            } => Some((project, query.as_deref(), *view)),
            Self::View {
                project,
                view,
                query,
            } => Some((project, query.as_deref(), Some(*view))),
            _ => None,
        }
    }

    /// Whether this source reads a project board.
    #[must_use]
    pub fn is_project(&self) -> bool {
        self.project().is_some()
    }

    /// The batch's short mark under each of its cells (D4): `E<n>` for an epic, `I<n>` for an
    /// iteration (its number, or the first digits of its title; `IT` without), `L` for a label,
    /// `V<view>` for a view, `LIST` for a list, `R` for the Reviews batch.
    #[must_use]
    pub fn mark(&self, iteration: Option<&Iteration>) -> String {
        match self {
            Self::Epic { reference } => {
                let number = reference.rsplit('#').next().unwrap_or_default();
                format!("E{number}")
            }
            Self::Iteration { .. } => {
                let digits = match iteration {
                    Some(Iteration::Number(number)) => number.to_string(),
                    Some(Iteration::Title(title)) => title
                        .chars()
                        .skip_while(|letter| !letter.is_ascii_digit())
                        .take_while(char::is_ascii_digit)
                        .collect(),
                    None => String::new(),
                };
                if digits.is_empty() {
                    "IT".to_owned()
                } else {
                    format!("I{digits}")
                }
            }
            Self::Label { .. } => "L".to_owned(),
            Self::View { view, .. } => format!("V{view}"),
            Self::List { .. } => "LIST".to_owned(),
            Self::Reviews {} => "R".to_owned(),
        }
    }

    /// The name a batch of this source gets when the user names none. A view's, and an
    /// iteration's whose filter is not my iteration's, says whose Items it takes (issue #12:
    /// "acme/6 view 2 · all assignees").
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Iteration {
                project,
                query: Some(query),
                ..
            } => match assignee_words(Some(query)) {
                mine if mine == ASSIGNED_TO_ME => format!("My iteration in {project}"),
                words => format!("Iteration in {project} · {words}"),
            },
            Self::Iteration { project, .. } => format!("My iteration in {project}"),
            Self::Epic { reference } => format!("Epic {reference}"),
            Self::Label {
                repo,
                label,
                milestone,
                search,
            } => {
                let what = label
                    .as_deref()
                    .map(|label| format!("label {label}"))
                    .or_else(|| {
                        milestone
                            .as_deref()
                            .map(|milestone| format!("milestone {milestone}"))
                    })
                    .or_else(|| search.as_deref().map(|search| format!("\"{search}\"")))
                    .unwrap_or_else(|| "issues".to_owned());
                format!("{what} in {repo}")
            }
            Self::View {
                project,
                view,
                query,
            } => format!(
                "{project} view {view} · {}",
                assignee_words(query.as_deref())
            ),
            Self::List { refs } if refs.len() == 1 => refs.first().cloned().unwrap_or_default(),
            Self::List { refs } => format!("{} issues", refs.len()),
            Self::Reviews {} => "Reviews".to_owned(),
        }
    }
}

/// The refusal of a second `newBatch` doc of the reviews source while one is open or waits to
/// be taken: two Reviews batches would list the same PRs twice.
pub(crate) const REVIEWS_BATCH_OPEN: &str = "a Reviews batch is open";

/// The refusal of `newItems: start` on a Reviews batch: each review item waits for the user's
/// Start, as no token is spent and nothing is approved before it (anti-goals 3 and 6).
pub(crate) const REVIEWS_ASK_FIRST: &str =
    "a Reviews batch asks before each new Item: newItems start is refused";

/// Why the inbox doc `doc` (id `id`) is refused for the Reviews batch, before it is stored
/// (answered `invalid`): a `newBatch` of the reviews source while a Reviews batch is live in
/// `state` or a `newBatch` of it waits in `inbox`; a `newBatch` or `batchSettings` doc that sets
/// `newItems: start` on a Reviews batch. None for every other doc, and for an id `inbox` holds
/// already: the store answers that one (a resend of the same submission is `ok`, its own batch
/// open since it was taken; another submission is `exists`).
#[must_use]
pub(crate) fn reviews_batch_refusal(
    state: &super::HudState,
    inbox: &BTreeMap<super::InboxId, super::InboxDoc>,
    id: &super::InboxId,
    doc: &super::InboxDoc,
) -> Option<String> {
    use super::InboxDoc;
    if inbox.contains_key(id) {
        return None;
    }
    let refusal = match doc {
        InboxDoc::NewBatch {
            source: Source::Reviews {},
            new_items,
            ..
        } => {
            if reviews_batch_is_open(state, inbox) {
                REVIEWS_BATCH_OPEN
            } else if *new_items == NewItems::Start {
                REVIEWS_ASK_FIRST
            } else {
                return None;
            }
        }
        InboxDoc::BatchSettings {
            batch,
            new_items: Some(NewItems::Start),
            ..
        } if state
            .workspace
            .batches
            .get(batch)
            .is_some_and(|batch| batch.source == Source::Reviews {}) =>
        {
            REVIEWS_ASK_FIRST
        }
        _ => return None,
    };
    Some(refusal.to_owned())
}

/// Whether a Reviews batch is live, or a `newBatch` doc of the reviews source waits to be taken.
fn reviews_batch_is_open(
    state: &super::HudState,
    inbox: &BTreeMap<super::InboxId, super::InboxDoc>,
) -> bool {
    let live = state
        .workspace
        .batches
        .values()
        .any(|batch| batch.is_live() && batch.source == Source::Reviews {});
    let waiting = inbox.values().any(|doc| {
        matches!(
            doc,
            super::InboxDoc::NewBatch {
                source: Source::Reviews {},
                done_at: None,
                ..
            }
        )
    });
    live || waiting
}

/// The scope a store of schema 7 or older wrote (`run.scope`, a `start` doc's `scope`): read
/// only by the store's migration, which writes it as a [`Source`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(crate) enum OldScope {
    /// A project board, with an optional filter and saved view.
    Project {
        project: String,
        #[serde(default)]
        query: Option<String>,
        #[serde(default)]
        view: Option<u32>,
    },
    /// An epic and its sub-issues.
    Epic {
        #[serde(rename = "ref")]
        reference: String,
    },
    /// A repository's open issues.
    Repo {
        repo: String,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        milestone: Option<String>,
        #[serde(default)]
        search: Option<String>,
    },
    /// An explicit list of issues.
    List { refs: Vec<String> },
}

impl From<OldScope> for Source {
    /// An old `project` scope reads as a [`Source::View`] when it names a view, else as a
    /// [`Source::Iteration`]; a `repo` scope as a [`Source::Label`].
    fn from(scope: OldScope) -> Self {
        match scope {
            OldScope::Project {
                project,
                query,
                view: Some(view),
            } => Self::View {
                project,
                view,
                query,
            },
            OldScope::Project {
                project,
                query,
                view: None,
            } => Self::Iteration {
                project,
                query,
                view: None,
            },
            OldScope::Epic { reference } => Self::Epic { reference },
            OldScope::Repo {
                repo,
                label,
                milestone,
                search,
            } => Self::Label {
                repo,
                label,
                milestone,
                search,
            },
            OldScope::List { refs } => Self::List { refs },
        }
    }
}

/// One usage window of the agent's plan (five hours or seven days).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UsageWindow {
    /// Percent of the window used; whatever number the status line wrote.
    #[ts(type = "number")]
    pub used_percentage: Number,
    /// When the window resets.
    pub resets_at: Timestamp,
}

/// The account's usage as the last `-p` call's stream showed it (`workspace.usage`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Usage {
    /// The model's display name.
    pub model: String,
    /// The model's id.
    pub model_id: String,
    /// The effort level; `null` when none was named (the engine's `-p` calls pass no
    /// `--effort`, and their stream names none).
    pub effort: Option<String>,
    /// The five-hour window; `null` when the stream has none.
    pub five_hour: Option<UsageWindow>,
    /// The seven-day window; `null` when the stream has none.
    pub seven_day: Option<UsageWindow>,
    /// When it was read.
    pub at: Timestamp,
}

/// The pause (spec §5.6): since when, and the work it holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Paused {
    /// When the user paused.
    pub at: Timestamp,
    /// Engine-only: the work the pause holds (`rules::pause`, the Pause table), handed out in
    /// order at Resume, once. Not written while empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(skip)]
    pub held: Vec<super::rules::Work>,
    /// Engine-only: the `next` each Item with held work had before the pause wrote its
    /// `paused: <the step that waits>` over it, put back at Resume. Not written while empty.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(skip)]
    pub before: BTreeMap<ItemId, Option<String>>,
}

/// The one-shot calls the usage hold rule holds (final review I2, spec §5.4 and §10 rule 9:
/// "all of them obey the usage rules"; `rules::usage_hold`): engine-only, stored so a restart
/// keeps it, handed out in order, once, when the usage drops below the rule or the rule changes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageHeld {
    /// The held calls, in the order they were held.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<super::rules::Work>,
    /// The `next` each Item with a held call had before the hold wrote its own over it, put
    /// back at the release.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub before: BTreeMap<ItemId, Option<String>>,
}

impl UsageHeld {
    /// Whether it holds nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.held.is_empty() && self.before.is_empty()
    }
}

/// One group of work with a [`Source`] and a name. It has no agents at once of its own (issue
/// #35): the machine's is the only limit, and a stored batch's `agentsAtOnce` is read and dropped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Batch {
    /// Its id: `run` for the batch a store of schema 7 held, `b<k>` for a new one. A result
    /// naming another batch is stale.
    pub id: BatchId,
    /// Its name, the user's or the source's label.
    pub name: String,
    /// Its short mark under each of its cells (`Source::mark`).
    pub mark: String,
    /// What it covers.
    pub source: Source,
    /// A project's iteration (its title, or a number); `null` when the source has none.
    #[serde(default)]
    pub iteration: Option<Iteration>,
    /// Where it is in its life.
    pub state: BatchState,
    /// What it does with a new Item after its first start card.
    #[serde(default)]
    pub new_items: NewItems,
    /// Its repositories, `owner/name`, each once.
    #[serde(default)]
    pub repos: BTreeSet<String>,
    /// When it began (the engine took its doc), in epoch milliseconds. A Worker's start adopts
    /// no row that started before it (`agents::started_since`); 0 filters nothing.
    #[ts(type = "number")]
    pub began_at: u64,
    /// When it became done or closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub done_at: Option<Timestamp>,
    /// Engine-only: whether its Board commit landed, so a batch resumed after a restart (D13)
    /// is carried over as the same batch read again only once it has its own board. Not
    /// written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub boarded: bool,
    /// Engine-only: a boarded batch resumed, and its task's Board commit has not landed
    /// (3B-U6): it follows its Workers and PRs, and only new starts wait (`Held::Board`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub board_awaited: bool,
    /// Why its source does not read now (3B-U4): a read that failed for good, which the batch
    /// reads again at each poll. Cleared by the Board commit, by a probe that reads, and when
    /// the batch ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub board_error: Option<String>,
    /// Engine-only: each Item its source names that another open batch holds, with that
    /// batch's name (§10 rule 8): its start card lists it "in batch <name>" and does not count
    /// it. Not written while empty.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(skip)]
    pub elsewhere: BTreeMap<ItemId, String>,
    /// Engine-only (P3 Task 6): the usage readings the batch saw while it was open, for its
    /// report (`batch_report::UsageMarks`). Not written while none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub usage_marks: Option<super::batch_report::UsageMarks>,
    /// Engine-only (issue #13): the pace of its ratings, its last wave and the rate card's
    /// bound (`rating_pace`). Not written while idle.
    #[serde(default, skip_serializing_if = "super::rating_pace::RatePace::is_idle")]
    #[ts(skip)]
    pub pace: super::rating_pace::RatePace,
    /// Engine-only (issue #30): the Status options of its project's board, as its Board commit
    /// read them: a repository of it whose Setup is read with no Board words gets them proposed
    /// (`repo_setup::board_from_options`). Not written while empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(skip)]
    pub status_options: Vec<String>,
}

impl Batch {
    /// Whether the batch still runs: booting or open.
    #[must_use]
    pub fn is_live(&self) -> bool {
        self.state.is_live()
    }
}

/// The workspace: always on, never started.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Workspace {
    /// The batches, in the order they began.
    pub batches: IndexMap<BatchId, Batch>,
    /// When the loose work began, in epoch milliseconds; `null` before the first loose Item.
    #[serde(default)]
    #[ts(type = "number | null")]
    pub loose_began_at: Option<u64>,
    /// The pause; `null` while not paused.
    #[serde(default)]
    pub paused: Option<Paused>,
    /// The account's usage as the last `-p` call showed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub usage: Option<Usage>,
    /// When the first launch ended (user-flow P5, D1): the Repositories screen's Continue or
    /// Skip, the `setupPassed` command (`machine_setup`). `null` while the HUD shows the first
    /// launch (absent on the wire); a store of P4 opens with it set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub setup_passed: Option<Timestamp>,
    /// Engine-only: each Question id prefix (an Item's id, a batch's id, or `run`) to the
    /// highest `<k>` asked, so an id is never reused after its Question was deleted.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(skip)]
    pub question_ids: BTreeMap<String, u64>,
    /// Engine-only: the highest `<k>` of a batch id `b<k>` given, so no batch id is reused.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[ts(skip)]
    pub batch_ids: u64,
    /// Engine-only: the repositories whose clone Jarvis knows is trusted (D4). A repository
    /// whose trust is being written or asked starts no Worker until it is here.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    #[ts(skip)]
    pub trusted: BTreeSet<String>,
    /// Engine-only: the repositories whose trust entry Jarvis writes (spec §9.1). A repository
    /// here starts no Worker until the write's result lands (`repo_asks::trusted`).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    #[ts(skip)]
    pub trusting: BTreeSet<String>,
    /// Engine-only: the one-shot calls the usage hold rule holds ([`UsageHeld`]). Not written
    /// while empty; never on the wire (`protocol::to_wire` scrubs it).
    #[serde(default, skip_serializing_if = "UsageHeld::is_empty")]
    #[ts(skip)]
    pub usage_held: UsageHeld,
    /// Engine-only (issue #96, `domain::token_budget`): the tokens one percent of the five
    /// hours costs, learned from the usage readings and the tokens counted over the same time.
    /// Not written while empty; never on the wire (`protocol::to_wire` scrubs it).
    #[serde(
        default,
        skip_serializing_if = "super::token_budget::TokenBudget::is_empty"
    )]
    #[ts(skip)]
    pub token_budget: super::token_budget::TokenBudget,
}

impl Workspace {
    /// The newest batch, live or not.
    #[must_use]
    pub fn last(&self) -> Option<&Batch> {
        self.batches.values().next_back()
    }

    /// The newest batch, live or not, to change.
    pub fn last_mut(&mut self) -> Option<&mut Batch> {
        self.batches.values_mut().next_back()
    }

    /// The batch the rules follow: in a batch's view (`batch_view`) its one batch, when it is
    /// booting or open; in the whole state the newest.
    #[must_use]
    pub fn live(&self) -> Option<&Batch> {
        self.last().filter(|batch| batch.is_live())
    }

    /// The live batch, to change.
    pub fn live_mut(&mut self) -> Option<&mut Batch> {
        self.last_mut().filter(|batch| batch.is_live())
    }

    /// Whether the live batch resumed and awaits its Board commit (3B-U6).
    #[must_use]
    pub fn board_awaited(&self) -> bool {
        self.live().is_some_and(|batch| batch.board_awaited)
    }

    /// When the newest batch began (in a batch's view, that batch); none without one.
    #[must_use]
    pub fn began_at(&self) -> Option<u64> {
        self.last().map(|batch| batch.began_at)
    }

    /// The id the next new batch gets, `b<k>`, and the counter after it.
    #[must_use]
    pub(crate) fn next_batch_id(&self) -> (BatchId, u64) {
        let k = self.batch_ids.saturating_add(1);
        (BatchId::of_counter(k), k)
    }
}

/// One line of "What holds work now" (the snapshot's `holds`, board 5.16;
/// `dispatch::holds_now`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HoldLine {
    /// The Item held.
    pub item: ItemId,
    /// Why, as a sentence: the engine's own line for the hold.
    pub reason: String,
    /// Why, as one of the board's reasons (Ruling R43): the HUD's short word.
    pub wait: super::question::StartWait,
}

/// What a model call of no Item is (bounded resources): a repository's setup read, or a
/// request's issue draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CallOf {
    /// A repository's setup read (`setup::read_setup`).
    Setup,
    /// A request's issue draft (`draft::draft`).
    Draft,
}

/// A model call of no Item that waits for a model place (bounded resources, the snapshot's
/// `callHolds`): no line of "What holds work now", which lists Items; the setup read's Items
/// say it themselves (their hold is the model place, not the setup).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CallHold {
    /// What the call is.
    pub what: CallOf,
    /// The repository it is for.
    pub repo: super::RepoName,
    /// The request a draft is for; none for a setup read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, as = "Option<super::InboxId>")]
    pub request: Option<super::InboxId>,
    /// The machine whose model places are full.
    pub host: super::HostName,
    /// Why, as a sentence: "waits for a model place on <machine>".
    pub reason: String,
    /// Why, as one of the board's reasons: `callPlace`.
    pub wait: super::question::StartWait,
}

/// Whether a count is 0, so it is not written.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's `skip_serializing_if` passes the field by reference"
)]
fn is_zero(count: &u64) -> bool {
    *count == 0
}

#[cfg(test)]
mod tests {
    use super::{
        Batch, BatchState, Iteration, OldScope, REVIEWS_ASK_FIRST, REVIEWS_BATCH_OPEN, Source,
        Usage, Workspace, reviews_batch_refusal,
    };
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    fn round_trip<T: serde::Serialize + serde::de::DeserializeOwned>(wire: &Value) -> Value {
        serde_json::to_value(serde_json::from_value::<T>(wire.clone()).unwrap()).unwrap()
    }

    fn batch() -> Value {
        serde_json::from_str(include_str!("../../../fixtures/samples/batch.json")).unwrap()
    }

    /// The sample batch with `fields` over it.
    fn batch_with(fields: &Value) -> Value {
        let mut wire = batch();
        for (key, value) in fields.as_object().unwrap() {
            wire[key] = value.clone();
        }
        wire
    }

    /// A batch's iteration is its title (an old store's form) or null, and either round-trips.
    #[test]
    fn iteration_title_or_null() {
        let titled = batch_with(&json!({"iteration": "Sprint 12"}));
        let parsed: Batch = serde_json::from_value(titled.clone()).unwrap();
        assert_eq!(
            parsed.iteration,
            Some(Iteration::Title("Sprint 12".to_owned()))
        );
        assert_eq!(round_trip::<Batch>(&titled), titled);
        let none = batch_with(&json!({"iteration": null}));
        assert_eq!(round_trip::<Batch>(&none), none);
    }

    /// R20: an older batch's `toggles` (a store of this branch's schema 8) are read and dropped.
    #[test]
    fn an_old_batchs_toggles_are_read_and_dropped() {
        let wire = batch_with(&json!({"toggles": {"copilot": true}}));
        let parsed: Batch = serde_json::from_value(wire.clone()).unwrap();
        let again = serde_json::to_value(&parsed).unwrap();
        assert_eq!(again.get("toggles"), None);
        assert_eq!(again, batch_with(&json!({})));
    }

    /// Issue #35: a batch has no agents at once of its own; a stored batch's is read and
    /// dropped, and the sample batch carries none.
    #[test]
    fn an_old_batchs_agents_at_once_is_read_and_dropped() {
        assert_eq!(batch().get("agentsAtOnce"), None, "the sample");
        let wire = batch_with(&json!({"agentsAtOnce": 1}));
        let parsed: Batch = serde_json::from_value(wire).unwrap();
        let again = serde_json::to_value(&parsed).unwrap();
        assert_eq!(again.get("agentsAtOnce"), None);
        assert_eq!(again, batch());
    }

    #[test]
    fn every_batch_state_parses() {
        for (word, state) in [
            ("booting", BatchState::Booting),
            ("open", BatchState::Open),
            ("done", BatchState::Done),
            ("closed", BatchState::Closed),
        ] {
            let mut wire = batch();
            wire["state"] = json!(word);
            assert_eq!(serde_json::from_value::<Batch>(wire).unwrap().state, state);
        }
    }

    #[test]
    fn the_live_batch_is_the_newest_booting_or_open_one() {
        let mut workspace = Workspace::default();
        assert!(workspace.live().is_none());
        let mut closed: Batch = serde_json::from_value(batch()).unwrap();
        closed.state = BatchState::Closed;
        workspace.batches.insert(closed.id.clone(), closed);
        assert!(workspace.live().is_none());
        assert!(workspace.last().is_some());
        let (id, k) = workspace.next_batch_id();
        assert_eq!((id.as_str(), k), ("b1", 1));
    }

    /// An old `project` scope reads as a view when it names one, else as an iteration; a
    /// `repo` scope as a label.
    #[test]
    fn an_old_project_scope_reads_as_iteration_or_view() {
        let source = |old: Value| Source::from(serde_json::from_value::<OldScope>(old).unwrap());
        assert_eq!(
            source(
                json!({"type": "project", "project": "acme/7", "view": 3, "query": "label:bug"})
            ),
            Source::View {
                project: "acme/7".to_owned(),
                view: 3,
                query: Some("label:bug".to_owned())
            }
        );
        assert_eq!(
            source(json!({"type": "project", "project": "acme/7",
                "query": "iteration:@current assignee:@me"})),
            Source::Iteration {
                project: "acme/7".to_owned(),
                query: Some("iteration:@current assignee:@me".to_owned()),
                view: None
            }
        );
        assert_eq!(
            source(json!({"type": "repo", "repo": "acme/api", "label": "bug"})),
            Source::Label {
                repo: "acme/api".to_owned(),
                label: Some("bug".to_owned()),
                milestone: None,
                search: None
            }
        );
    }

    #[test]
    fn a_view_source_view_is_a_number() {
        let wire = json!({"type": "view", "project": "acme/7", "view": 3});
        assert_eq!(round_trip::<Source>(&wire), wire);
        let text = json!({"type": "view", "project": "acme/7", "view": "3"});
        assert!(serde_json::from_value::<Source>(text).is_err());
    }

    #[test]
    fn each_source_has_its_mark() {
        let source = |wire: Value| serde_json::from_value::<Source>(wire).unwrap();
        let iteration = source(json!({"type": "iteration", "project": "acme/7"}));
        assert_eq!(
            source(json!({"type": "epic", "ref": "acme/demo#40"})).mark(None),
            "E40"
        );
        assert_eq!(iteration.mark(Some(&Iteration::Number(12))), "I12");
        assert_eq!(
            iteration.mark(Some(&Iteration::Title("Sprint 12 (May)".to_owned()))),
            "I12"
        );
        assert_eq!(iteration.mark(None), "IT");
        assert_eq!(
            source(json!({"type": "label", "repo": "acme/api", "label": "bug"})).mark(None),
            "L"
        );
        assert_eq!(
            source(json!({"type": "view", "project": "acme/7", "view": 3})).mark(None),
            "V3"
        );
        assert_eq!(
            source(json!({"type": "list", "refs": ["acme/api#1"]})).mark(None),
            "LIST"
        );
    }

    /// Issue #12: a view's name says whose Items it takes ("assigned to me", or "all
    /// assignees" with no assignee filter), and so does an iteration's whose filter is not
    /// mine; my iteration keeps its name.
    #[test]
    fn a_project_sources_name_says_whose_items_it_takes() {
        let label = |wire: Value| serde_json::from_value::<Source>(wire).unwrap().label();
        assert_eq!(
            label(json!({"type": "view", "project": "acme/6", "view": 2,
                "query": "assignee:@me"})),
            "acme/6 view 2 · assigned to me"
        );
        assert_eq!(
            label(json!({"type": "view", "project": "acme/6", "view": 2})),
            "acme/6 view 2 · all assignees"
        );
        assert_eq!(
            label(json!({"type": "view", "project": "acme/6", "view": 2,
                "query": "label:bug assignee:ann,bob"})),
            "acme/6 view 2 · assigned to ann, bob"
        );
        assert_eq!(
            label(json!({"type": "iteration", "project": "acme/6",
                "query": "iteration:@current assignee:@me"})),
            "My iteration in acme/6"
        );
        assert_eq!(
            label(json!({"type": "iteration", "project": "acme/6"})),
            "My iteration in acme/6",
            "an old store's iteration"
        );
        assert_eq!(
            label(json!({"type": "iteration", "project": "acme/6", "query": "label:bug"})),
            "Iteration in acme/6 · all assignees"
        );
    }

    /// A batch of `source` (wire form) in state `state`, as the workspace's only batch `b1`.
    fn with_batch(source: &Value, state: &str) -> crate::domain::HudState {
        let wire = batch_with(&json!({"source": source, "state": state}));
        let batch: Batch = serde_json::from_value(wire).unwrap();
        let mut hud = crate::domain::HudState::default();
        hud.workspace.batches.insert(batch.id.clone(), batch);
        hud
    }

    fn new_batch(source: &Value, new_items: &str) -> crate::domain::InboxDoc {
        serde_json::from_value(json!({
            "kind": "newBatch", "source": source, "name": null, "newItems": new_items,
            "at": "2026-12-07T09:20:00Z", "doneAt": null, "note": null
        }))
        .unwrap()
    }

    /// The id of the doc each refusal reads; none of the inboxes below holds it unless named.
    fn doc_id() -> crate::domain::InboxId {
        crate::domain::InboxId::new("1796634000002-new-batch-c").unwrap()
    }

    fn reviews() -> Value {
        json!({"type": "reviews"})
    }

    /// The Reviews batch grows as new PRs request a review: it never ends by itself, and says
    /// "all done for now" instead. Its wire form has no field, its mark is `R`, its name
    /// `Reviews`.
    #[test]
    fn a_reviews_batch_grows() {
        let source: Source = serde_json::from_value(reviews()).unwrap();
        assert_eq!(source, Source::Reviews {});
        assert_eq!(round_trip::<Source>(&reviews()), reviews());
        assert!(!crate::domain::batch_report::ends_by_itself(&source));
        assert_eq!(source.mark(None), "R");
        assert_eq!(source.label(), "Reviews");
    }

    /// A Reviews batch is fixed at `newItems: ask`: a `newBatch` or a `batchSettings` doc that
    /// sets `start` on it is refused; `ask`, and `start` on another batch, are not.
    #[test]
    fn a_reviews_batch_refuses_new_items_start() {
        let none = crate::domain::HudState::default();
        let inbox = BTreeMap::new();
        assert_eq!(
            reviews_batch_refusal(&none, &inbox, &doc_id(), &new_batch(&reviews(), "start"))
                .as_deref(),
            Some(REVIEWS_ASK_FIRST)
        );
        let settings = |new_items: &str| -> crate::domain::InboxDoc {
            serde_json::from_value(json!({
                "kind": "batchSettings", "batch": "b1", "newItems": new_items,
                "close": false, "at": "2026-12-07T09:20:00Z", "doneAt": null, "note": null
            }))
            .unwrap()
        };
        let open = with_batch(&reviews(), "open");
        assert_eq!(
            reviews_batch_refusal(&open, &inbox, &doc_id(), &settings("start")).as_deref(),
            Some(REVIEWS_ASK_FIRST)
        );
        assert_eq!(
            reviews_batch_refusal(&open, &inbox, &doc_id(), &settings("ask")),
            None
        );
        let iteration = with_batch(&json!({"type": "iteration", "project": "acme/6"}), "open");
        assert_eq!(
            reviews_batch_refusal(&iteration, &inbox, &doc_id(), &settings("start")),
            None
        );
    }

    /// One Reviews batch at a time: a second `newBatch` of the reviews source is refused while
    /// one is booting or open, or while one waits in the inbox; a closed one refuses nothing of
    /// its own.
    #[test]
    fn a_second_open_reviews_batch_is_refused() {
        let inbox = BTreeMap::new();
        let doc = new_batch(&reviews(), "ask");
        for state in ["booting", "open"] {
            assert_eq!(
                reviews_batch_refusal(&with_batch(&reviews(), state), &inbox, &doc_id(), &doc)
                    .as_deref(),
                Some(REVIEWS_BATCH_OPEN),
                "{state}"
            );
        }
        let waiting = BTreeMap::from([(
            crate::domain::InboxId::new("1796634000000-new-batch-a").unwrap(),
            doc.clone(),
        )]);
        assert_eq!(
            reviews_batch_refusal(
                &crate::domain::HudState::default(),
                &waiting,
                &doc_id(),
                &doc
            )
            .as_deref(),
            Some(REVIEWS_BATCH_OPEN)
        );
        assert_eq!(
            reviews_batch_refusal(&with_batch(&reviews(), "closed"), &inbox, &doc_id(), &doc),
            None
        );
    }

    /// Task 6a: a `newBatch` of the reviews source with no Reviews batch open is taken; a resend
    /// of an id the inbox holds is the store's to answer (the same submission `ok`), never a
    /// second Reviews batch.
    #[test]
    fn a_reviews_batch_begins_and_its_resend_is_not_refused() {
        let doc = new_batch(&reviews(), "ask");
        let none = crate::domain::HudState::default();
        assert_eq!(
            reviews_batch_refusal(&none, &BTreeMap::new(), &doc_id(), &doc),
            None
        );
        let taken = BTreeMap::from([(doc_id(), doc.clone())]);
        let open = with_batch(&reviews(), "open");
        assert_eq!(reviews_batch_refusal(&open, &taken, &doc_id(), &doc), None);
        let other = crate::domain::InboxId::new("1796634000001-new-batch-b").unwrap();
        assert_eq!(
            reviews_batch_refusal(&open, &taken, &other, &doc).as_deref(),
            Some(REVIEWS_BATCH_OPEN)
        );
    }

    #[test]
    fn usage_windows_may_be_null() {
        let mut usage: Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/usage.json")).unwrap();
        usage["fiveHour"] = Value::Null;
        usage["sevenDay"] = Value::Null;
        assert_eq!(round_trip::<Usage>(&usage), usage);
    }

    #[test]
    fn the_engine_only_fields_are_not_written_empty() {
        let plain = round_trip::<Workspace>(&json!({"batches": {}}));
        for key in ["questionIds", "batchIds", "trusted", "trusting", "usage"] {
            assert!(plain.get(key).is_none(), "{key}");
        }
        assert_eq!(plain["paused"], Value::Null);
    }
}
