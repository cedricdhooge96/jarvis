use std::collections::{BTreeMap, BTreeSet};

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::domain::examples::{agents_rows, at, cell, item_id, with_rows};

use crate::domain::repo_settings::ConflictWay;

use crate::domain::dispatch::WAITS_FOR_ANSWER;

use crate::domain::park::parked;

use crate::domain::worker::{StartKind, WorkerName};

use super::{
    BoardCommit, BoardRead, NotResumed, Patch, RatingOutcome, RatingSubject, Taking, Wake, Work,
    WorkContext, WorkOutcome, WorkResult, WorkerEvent, apply, blocked_end, in_context, resume,
    resuming, take,
};

use crate::domain::carry::examples::{hash, rated, rating};

use crate::domain::commands::restart_room;

use crate::domain::dispatch::Held;

use crate::domain::start_card::is_gate;

use crate::domain::item::PendingWork;

use crate::domain::probe::{BoardChange, GoneAs};

use crate::domain::probe::{GONE_CLOSED, GONE_LEFT_THE_SCOPE};

use crate::domain::workspace::BatchState;
use crate::domain::{
    BatchId, BoardFields, Class, CopilotRule, Decided, HoldMove, HoldOutcome, HudState, InboxDoc,
    InboxId, IssueKey, ItemId, Question, QuestionId, RepoName, Row, Timestamp, Worker, WorkerState,
};

mod support;

use support::*;

use crate::domain::agents::AgentRow;

use crate::domain::rating::TextHash;

use crate::domain::transcript::TranscriptTail;

use crate::domain::worker::WAITS_FOR_PERMISSION;

use crate::domain::HostName;

use std::path::Path;

use crate::domain::Decision;

use crate::domain::held_call::Grant;
use crate::domain::worker::is_input_wait;

use crate::domain::relay::{
    HELD_AGAIN, allowed_note, approved_text, denied_note, denied_text, now_waits_on_another_call,
    relayed_questions,
};

use super::{AdoptedRow, adopt_rows, in_context_full, orphans};

mod agents_dispatch;
/// User-flow P3 Task 3: many batches and the loose group.
mod batch_end;
/// Issue #14: a close names what stops; a closed batch's Remove.
mod batch_remove;

mod batches;

/// Issue #30: a block the board makes, what ends it, and its retry.
mod board_blocks;
mod checks;
/// Issue #152: CI that did not start is started once, and an approved PR never waits on CI unseen.
mod ci_start;
/// Spec §9.1: the claim before a first start.
mod claim;
/// Spec §5.6: the clean up after the merge.
mod clean_up;
/// Ruling I-8: the close of a batch takes back each start in flight.
mod close_mid_start;
/// Review desk Task 17a: the deep review on demand and its draft.
mod deep_review;
mod died_in_work;
/// Bounded resources Task 3: every end of an Item cleans up.
mod end_paths;
/// Review desk Task 13: the fast lane.
mod fast_lane;
mod lane_approval;
/// The Review desk's final review: an ended review item the search lists again.
mod listed_again;
mod no_clone;
/// User-flow P4 Task 5: own steps at five points.
mod own_steps;
/// P3 Task 5: the workspace's pause, Resume and Stop the agent.
mod pause;
mod permission_relay;
mod poll_and_caps;
/// Review desk Task 8: the quick read's rules.
mod quick_read;
/// Issue #13: a large batch rates in waves.
mod rate_pace;
mod reconcile;
mod results_and_commands;
mod resume;
mod review;
/// Review desk Task 11: the Review card.
mod review_card;
/// Review desk Task 6c: a review item's repository after Start.
mod review_connect;
/// Review desk Task 4: a review item lives by its PR, not by the search.
mod review_items;
/// Review desk Task 6a: the Reviews start card.
mod review_round;
mod review_start;
/// Review desk Task 10: the review write, sent once at the commit Jarvis read.
mod review_write;
/// Review desk Task 3b: the Reviews batch's close.
mod reviews_batch;
mod start_and_board;
/// User-flow P3 Task 4a: a batch's start card.
mod start_card;
/// Review desk Task 18a: take over a trusted bot's PR on its own branch.
mod take_over;
/// Ruling I-8: a Stop while a Worker's start is in flight.
mod trust;
mod worker_poll;

/// Plan 2B Task 6: the per-Item queue, its delivery, and a new Worker on a branch.
mod delivery;

mod qa_author;

/// Issue #77: per change, manual QA or none, and the user's override.
mod qa_need;

/// Issue #84: the QA readiness check and Restart the QA server.
mod qa_ready;

/// Issue #83: the server environment values and the fixed QA port.
mod qa_port;

/// Issue #85: the QA plan's mode, and the serve of a production preview at the card.
mod qa_preview;

/// Bounded resources, Task 11: the engine runs the QA dev server.
mod qa_server;

/// User-flow P4 Task 7: the Research flow and its REPORT card (the hand-off's successor).
mod research;

/// User-flow P4 Task 8: the Brainstorm flow, its question cards and its DESIGN card.
mod brainstorm;

mod design_route;

/// Plan 2C, Task 9: the On Hold proposal from a rating's `dependsOn` (2C-U11), its
/// `confirm`, and Yes's writes through the poll's work queue.
mod on_hold;

/// User-flow P4 Task 4: the Ask me card (D10).
mod ask_me;
/// Ruling R40: a deleted flow (back to the proposal, or the copy kept).
mod deleted_flow;
mod escalation;
/// User-flow P4 Task 6: which flow for an Item; Quick fix and Quick task.
mod flow_choice;
/// User-flow P4 Task 11: the flow file, its card, Export, Import, History and Restore.
mod flow_file;
/// User-flow P4 Task 3: step switches, Run when, one verdict for the rules and the preview.
mod flow_steps;
/// User-flow P4 Task 4: If it fails (D11), and RETRY reads the flow again (D3).
mod if_fails;
mod merge_asks;
/// Task 6e (spec §8.7): the usage window rule before each `--bg` start, its probe and card.
mod migrated_flows;
/// User-flow P2 Task 3: the Plan card; the user approves every plan.
mod plan;
/// Issue #94: two Items of a batch plan to change the same file.
mod plan_overlap;
mod plan_review;
/// Task 9: the Worker gets the plan; no Worker of an Item planned first starts without one.
mod plan_start;
mod planner;
/// Issue #115: the Worker changes its open PR's text through Jarvis.
mod pr_body;
mod pr_reads;
/// P1 Task 10: the engine pushes the branch and opens the PR.
mod publish;
mod routes;
mod setup;
/// Issue #131: a PR's screenshots, pushed to `assets/pr-<n>` and put in its body.
mod shots;
/// Issue #37: the split of the user's part of a blocked Item into a sub-issue.
mod split;
/// User-flow P2 Task 2: the one step record and the step strip.
mod strip;
/// Task 6e (spec §8.9): a try's wall-clock budget, its clock and the stop at twice it.
mod try_clock;
/// Bounded resources, Task 12: a session stops when its turn ends.
mod turn_end;
/// Issue #78: a Worker that reports the usage limit waits for the reset.
mod usage_limit;
mod window;

/// Task 4c: a sub-patch folded into a commit's patch keeps its routing lines.
#[test]
fn a_sub_patchs_routing_lines_survive_the_fold() {
    use crate::domain::routing::RoutingEvent;

    let line = |five_hour| {
        RoutingEvent::Window {
            five_hour: Some(five_hour),
            seven_day: None,
        }
        .at(&at("2026-11-13T09:00:00.000Z"))
    };
    let trust = || Work::Trust {
        repo: RepoName::new("acme/demo").unwrap(),
        host: None,
    };
    let mut patch = Patch {
        events: vec![line(1)],
        ..Patch::default()
    };
    let (state, _) = running();
    let sub = Patch {
        state: Some(state.clone()),
        work: vec![trust()],
        events: vec![line(2)],
        ..Patch::default()
    };

    assert_eq!(patch.fold(sub), Some(state));
    assert_eq!(patch.work, [trust()]);
    assert_eq!(patch.events, [line(1), line(2)]);
}

/// Task 4c's review: a sub-patch folded into a commit's patch keeps its Questions to notify.
#[test]
fn a_sub_patchs_asked_questions_survive_the_fold() {
    let question = |id| QuestionId::new(id).unwrap();
    let mut patch = Patch {
        asked: vec![question("acme-demo-7-q1")],
        ..Patch::default()
    };
    let sub = Patch {
        asked: vec![question("acme-demo-8-q1")],
        ..Patch::default()
    };

    assert_eq!(patch.fold(sub), None);
    assert_eq!(
        patch.asked,
        [question("acme-demo-7-q1"), question("acme-demo-8-q1")]
    );
}
