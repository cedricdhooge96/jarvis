//! The engine's domain model: pure types and rules, no I/O, no async, no wire framing.
//!
//! The docs here (`HudState`, `Item`, `Question`, `InboxDoc`, `InboxEntry`) are the
//! protocol's published language: they carry `serde` and `ts-rs` derives and travel
//! inside the frames unchanged.

use std::collections::BTreeMap;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub(crate) mod agents;
pub(crate) mod ai_reviewer;
pub mod allow_list;
pub(crate) mod answers;
pub(crate) mod archive;
pub(crate) mod asked;
pub(crate) mod batch_remove;
pub mod batch_report;
pub(crate) mod batch_view;
mod board;
pub(crate) mod brainstorm;
pub mod branch_name;
pub mod by_hand;
pub(crate) mod card_catch_up;
pub(crate) mod carry;
pub mod change_facts;
pub mod checks;
pub(crate) mod ci_start;
pub(crate) mod ci_workflows;
pub(crate) mod claim;
pub mod clean_up;
pub mod cli_agent;
pub(crate) mod clone_folder;
mod commands;
pub mod deep_review;
pub(crate) mod design;
pub mod design_check;
pub(crate) mod dispatch;
pub mod dispute;
pub(crate) mod epic;
#[cfg(test)]
pub(crate) mod examples;
pub mod fast_lane;
pub(crate) mod fix_round;
pub mod flow;
pub mod flow_file;
pub mod flow_history;
pub mod flow_step;
pub(crate) mod follow;
mod gateway;
mod github;
pub(crate) mod guard;
pub mod held_call;
pub mod hold;
mod host;
mod ids;
mod inbox;
pub mod issue_draft;
pub(crate) mod issue_facts;
mod item;
pub mod lane_approval;
pub mod log_purge;
pub mod machine_setup;
pub(crate) mod make_issues;
mod merge;
pub mod own_step;
pub(crate) mod park;
pub(crate) mod plan_base;
pub mod plan_card;
pub(crate) mod plan_claims;
pub mod plan_files;
pub mod plan_review;
pub(crate) mod planner;
pub(crate) mod pr_actions;
pub(crate) mod pr_branch;
pub mod pr_facts;
pub(crate) mod pr_merge;
pub(crate) mod pr_ref;
pub mod pr_template;
pub(crate) mod probe;
pub mod prompt;
pub mod publish;
pub mod qa;
pub mod qa_need;
pub mod qa_port;
pub mod qa_preview;
pub mod qa_ready;
pub mod qa_run;
mod question;
pub mod quick_read;
#[doc(hidden)]
pub mod rater_bench;
mod rating;
pub mod rating_pace;
pub(crate) mod relay;
pub mod remote_edit;
pub(crate) mod remote_path;
pub(crate) mod repo_asks;
pub mod repo_settings;
pub mod repo_setup;
pub(crate) mod request;
pub mod research;
pub mod review;
pub mod review_card;
pub(crate) mod review_connect;
pub mod review_decisions;
pub mod review_items;
pub mod review_round;
pub(crate) mod review_start;
pub mod review_write;
pub mod room;
pub mod routing;
pub(crate) mod rules;
mod scope;
pub mod seeded;
pub mod setup_call;
pub mod setup_card;
pub mod setup_detect;
pub mod shots;
mod slice;
pub mod split;
pub(crate) mod start_card;
pub mod step_strip;
pub mod sweep;
pub mod tailnet;
pub(crate) mod take_over;
mod template;
pub(crate) mod text;
pub mod token_budget;
pub mod token_use;
pub mod tools;
pub(crate) mod transcript;
pub(crate) mod trust;
pub mod umbrella;
pub mod worker;
pub(crate) mod worker_question;
pub(crate) mod worker_tools;
mod workspace;

pub(crate) use board::{
    Blocker, BoardContext, BoardEntry, BoardItem, CloneCandidate, FieldValue, LinkedPr, Nodes,
    Repository, project_entry, rows_of, view_query,
};
pub use board::{
    BoardFields, BoardIds, Issue, IssueCard, IssueKey, IssueState, NO_CLONE_HINT, NoCardToMove,
    PullRequestState, Row, StatusWords, UmbrellaChild, card_to_move, on_many_boards_line,
};
pub use cli_agent::{
    AgentCall, AgentEnv, AgentOutput, AgentResult, CliAgent, HostTools, ToolPolicy, UsageWindows,
    UsdCap,
};
pub(crate) use gateway::PAIRING_TTL_MS;
pub use gateway::{
    AskId, AskIdError, DEFAULT_GATEWAY_PORT, Device, DeviceAuth, DeviceId, DeviceIdError,
    DeviceName, DeviceNameError, Gateway, GatewaySettings, GatewayStatus, MAX_ASKS,
    PAIR_BY_ITSELF_DEFAULT, PairRefusal, PairedBy, Pairing, PairingAsk, PairingCode, PortRefusal,
    Token, TokenHash, device_name_of, may_ask, pair_url,
};
pub use github::{
    BackOff, CallKind, FoundIssue, GithubState, IssueComment, Opened, Resource, TOKEN_REFUSED,
    WriteOutcome,
};
pub(crate) use github::{
    Budget, Classified, GithubHealth, MIN_POLL, RateHeaders, Seen, Wait, may_send, poll_interval,
    pr_reads_now, retry_after,
};
pub(crate) use hold::{HoldMove, HoldOutcome, needs_hold};
pub(crate) use host::{
    AUTO_BUILDS_UNREAD, DEFAULT_CALLS_AT_ONCE, Machine, builds_auto, next_retry, path_on,
};
pub use host::{
    AccountFit, GithubSignIn, HostConfig, HostKind, HostList, HostListRefusal, HostName,
    HostNameError, HostSettings, HostState, MAX_CLOCK_OFF, TestStep, TestStepName, account_fit,
    account_refusal, accounts_disagree, clock_off, test_passed, tick_refusals, workspace_account,
};
pub use ids::{
    AssetId, BatchId, FlowId, IdError, InboxId, IssueNodeId, ItemId, OwnStepId, PrNodeId,
    QuestionId, RefNodeId, RepoName, ReviewerId, ThreadId, Timestamp,
};
pub(crate) use inbox::{Attachment, CommandType, Decision, agent_hooks, inbox_names_asset};
pub use inbox::{InboxDoc, InboxEntry, RowChoice, UsageRules};
pub(crate) use item::unread_rating;
pub use item::{Class, Item, ItemNumber, SessionActivity, StartChoice};
pub use merge::merge;
pub use pr_merge::BranchDeletion;
pub(crate) use probe::{BoardChange, GoneAs, ProbeDiff, PullLine, gone_as};
pub use probe::{BoardProbe, PrKey, ProbeKey, ProbeLine, ReviewLines, probe_diff};
pub(crate) use question::question_title;
pub use question::{QaRun, QaRunResult, QaRunVerdict, QaTest};
pub use question::{Question, StartAutomatic, StartRead, StartRow, StartWait};
pub use rating::{
    BranchCheck, COST_CAP_STOP, ChangedFile, Comment, LinkedPrFacts, ParentFacts, RATER_BUDGET,
    RATER_TIMEOUT, RaterInput, Rating, RatingFacts, RatingRefusal, RatingRules, TASK_LEAD,
    linked_pr_of, parse_rating, rater_call, rater_prompt, rating_schema, text_hash,
};
pub use rating::{CherryPickRule, CopilotRule};
pub(crate) use rating::{
    Decided, RATINGS_AT_ONCE, RatingPr, TextHash, branch_check_argv, branch_listed,
    cherry_pick_branch, rating_fields, rating_object, resume_branch_of, resume_not_used, validate,
    with_override_note,
};
pub use routing::Tier;
pub use rules::file_card;
pub(crate) use rules::{Begin, RatingOutcome, WorkerEvent};
pub use rules::{BoardRead, Patch, RatingSubject, Work, WorkOutcome, WorkResult};
pub(crate) use scope::{probe_resource, scope_targets};
pub(crate) use slice::inbox_slice;
pub use workspace::{
    Batch, BatchState, CallHold, CallOf, HoldLine, Iteration, NewItems, Paused, Source, Usage,
    UsageHeld, UsageWindow, Workspace,
};
pub(crate) use workspace::{OldScope, reviews_batch_refusal};

#[cfg(test)]
pub(crate) use item::{Worker, WorkerState};

/// The `hud/state` doc, which the engine alone writes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HudState {
    /// The workspace: always present, with its batches. A state written without one (a test's
    /// `{"items": {}, "questions": {}}`) reads an empty one.
    #[serde(default)]
    pub workspace: Workspace,
    /// The Items, of every batch and the loose ones, in the order the start step puts them
    /// (dispatch order); the store and the frames keep that order.
    pub items: IndexMap<ItemId, Item>,
    /// The open Questions.
    pub questions: BTreeMap<QuestionId, Question>,
    /// The connected repositories, each with where its Setup stands (`repo_setup`); a state
    /// with none leaves the key out.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(optional, as = "Option<BTreeMap<RepoName, repo_setup::RepoEntry>>")]
    pub repos: BTreeMap<RepoName, repo_setup::RepoEntry>,
    /// Engine-only: the HUD never reads it. The sessions each Worker and Agent had, kept until
    /// their logs are purged [`log_purge::LOG_DAYS`] after their worktree's clean up
    /// (`log_purge`); it outlives any batch, as `repos` does. A state with none leaves the key out.
    #[serde(rename = "sessionLogs", default, skip_serializing_if = "Vec::is_empty")]
    #[ts(skip)]
    pub session_logs: Vec<log_purge::SessionLogs>,
    /// Engine-only (it holds prompt text): each repository's flow file as the engine last read
    /// it, the version the user accepted and the one the open card offers (`flow_file`, P4
    /// Task 11); the snapshot shows each as its `flows.<repo>.file`. A state with none leaves
    /// the key out.
    #[serde(
        rename = "flowFiles",
        default,
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[ts(skip)]
    pub flow_files: BTreeMap<RepoName, flow_file::FileRecord>,
    /// Engine-only: what a debug engine's `--seed` wrote into this store from a fixture
    /// (`seeded`, issue #15), so a release engine sets its inbox docs aside and asks the test
    /// data card. A store no seed wrote, or one whose card was answered, leaves the key out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub seeded: Option<seeded::SeededMark>,
}
