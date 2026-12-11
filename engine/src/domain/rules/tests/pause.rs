//! P3 Task 5 (spec §5.6, the plan's Pause table): Pause holds every step change until Resume;
//! each agent finishes its step. Stop the agent stops one Worker (board 6.6).

use super::checks::{checking, failed, ran, ready, running_checked};
use super::pr_reads::{answered, in_review, merge_of, open, open_case};
use super::*;
use crate::domain::checks::ChecksResult;
use crate::domain::clean_up::Base;
use crate::domain::held_call::Grant;
use crate::domain::hold::{BlockedLine, HoldOrder};
use crate::domain::inbox::Decision;
use crate::domain::pr_merge::MergeOrder;
use crate::domain::probe::PrKey;
use crate::domain::request::RequestNumber;
use crate::domain::rules::pause::{
    ALREADY_PAUSED, NO_AGENT_RUNS, NOT_PAUSED, PAUSED_LEAD, STOPPED_BY_YOU, held_while_paused,
};
use crate::domain::workspace::Paused;
use crate::domain::{PrNodeId, ReviewerId, ThreadId};

const ITEM: &str = "acme-demo-15";

fn key() -> IssueKey {
    issue_key("acme/demo", 15)
}

fn pr_key() -> PrKey {
    PrKey {
        repo: RepoName::new("acme/demo").unwrap(),
        number: 31,
        item: item_id(ITEM),
    }
}

fn resume_with(text: &str) -> Work {
    Work::Resume {
        item: item_id(ITEM),
        session_id: "session-acme-demo-15".to_owned(),
        text: text.to_owned(),
        since: None,
        rule: None,
        docs: Vec::new(),
        orphan: false,
    }
}

fn dispatch() -> Work {
    Work::Dispatch {
        item: item_id(ITEM),
        port: None,
        stored: None,
        orphan: false,
        kind: StartKind::First,
    }
}

fn stop_then(then: Option<Work>) -> Work {
    Work::Stop {
        item: item_id(ITEM),
        id: "fake-acme-demo-15".to_owned(),
        then: then.map(Box::new),
    }
}

/// One sample of each `Work` kind, its name by an exhaustive match: a new kind fails to compile
/// until it has a row in the Pause table and a sample here.
#[expect(
    clippy::too_many_lines,
    reason = "one sample per Work kind, in the enum's order"
)]
fn samples() -> Vec<Work> {
    let repo = RepoName::new("acme/demo").unwrap();
    let item = item_id(ITEM);
    let samples = vec![
        Work::Rate {
            item: item.clone(),
            subject: RatingSubject::Issue(key()),
        },
        Work::Rate {
            item: item.clone(),
            subject: RatingSubject::Request {
                repo: repo.clone(),
                number: RequestNumber::of(&crate::domain::item::ItemNumber::Text(
                    "req-1".to_owned(),
                ))
                .unwrap(),
                text: "Sort the list".to_owned(),
            },
        },
        Work::ReadRequest {
            request: id("1793534400000-request-r"),
            key: key(),
            hold: None,
        },
        Work::DraftIssue {
            request: id("1793534400000-request-r"),
            repo: repo.clone(),
            text: "Sort the list".to_owned(),
        },
        Work::CreateIssue {
            request: id("1793534400000-request-r"),
            draft: id("1793534400100-issueDraft-d"),
            repo: repo.clone(),
            title: "Sort the list".to_owned(),
            body: "Sort it.\n\n## Done when\n- It is sorted.".to_owned(),
        },
        Work::FindIssues {
            item: item_id("acme-demo-15"),
            repo: repo.clone(),
            since: crate::domain::Timestamp::new("2026-11-22T09:12:00.000Z").unwrap(),
        },
        Work::CreateIssues {
            item: item_id("acme-demo-15"),
            issues: vec![(
                0,
                crate::domain::hold::NewIssue {
                    repo: repo.clone(),
                    title: "Backfill the card ids".to_owned(),
                    body: "From the research of #15.".to_owned(),
                },
            )],
        },
        Work::Trust {
            repo: repo.clone(),
            host: None,
        },
        Work::CloneRepo {
            repo: repo.clone(),
            host: crate::domain::HostName::new("Ubuntu").unwrap(),
        },
        Work::TrustAtConnect {
            repo: repo.clone(),
            host: crate::domain::HostName::new("Ubuntu").unwrap(),
        },
        Work::ReadAccess { repo: repo.clone() },
        dispatch(),
        stop_then(Some(dispatch())),
        resume_with("fix: the review"),
        Work::Relay {
            item: item.clone(),
            question: qid("acme-demo-15-1"),
            inbox: id(APPROVAL),
            decision: Decision::Allow,
        },
        Work::Tail { item: item.clone() },
        Work::Serve {
            repo: repo.clone(),
            host: None,
            parts: Vec::new(),
        },
        Work::ServeQa {
            target: crate::domain::qa_port::QaFor::Item,
            item: item.clone(),
            host: None,
            worktree: std::path::PathBuf::from(".claude/worktrees/gh-15"),
            port: 5174,
            sha: "3f9a2c1d4e5f".to_owned(),
            env: Vec::new(),
        },
        Work::StopQa {
            item: item.clone(),
            target: crate::domain::qa_port::QaFor::Item,
        },
        Work::Qa {
            target: crate::domain::qa_port::QaFor::Item,
            item: item.clone(),
            url: "n/a".to_owned(),
            sha: "3f9a2c1".to_owned(),
        },
        Work::RunQa {
            item: item.clone(),
            question: crate::domain::QuestionId::new("acme-demo-12-1").unwrap(),
            at: crate::domain::examples::at(NOW),
        },
        Work::CheckQaReady {
            item: item.clone(),
            question: crate::domain::QuestionId::new("acme-demo-12-1").unwrap(),
            at: crate::domain::examples::at(NOW),
        },
        Work::ReadReport {
            item: item.clone(),
            key: key(),
        },
        Work::Comment {
            item: item.clone(),
            key: key(),
            body: "hand-off".to_owned(),
        },
        Work::ReadDepends {
            item: item.clone(),
            key: key(),
            numbers: vec![7],
        },
        Work::ReadBlocker {
            item: item.clone(),
            key: key(),
            line: BlockedLine {
                reason: "needs #7".to_owned(),
                repo: None,
                issues: vec![issue_key("acme/demo", 7)],
            },
        },
        Work::Hold(HoldOrder {
            item: item.clone(),
            key: key(),
            blockers: vec![issue_key("acme/demo", 7)],
            new_issue: None,
            card: true,
            why: "blocked by #7".to_owned(),
            draft: None,
            linked_before: false,
        }),
        Work::CheckHold {
            item: item.clone(),
            key: key(),
        },
        Work::ReadPr {
            item: item.clone(),
            key: pr_key(),
        },
        Work::Resolve {
            item: item.clone(),
            key: pr_key(),
            pr: PrNodeId::new("PR_1"),
            threads: vec![ThreadId::new("PRRT_1")],
            ask_again: None,
        },
        Work::RequestReviews {
            item: item.clone(),
            key: pr_key(),
            pr: PrNodeId::new("PR_1"),
            head: "3f9a2c1d4e5f".to_owned(),
            reviewers: vec![("ann".to_owned(), ReviewerId::new("U_1"))],
        },
        Work::DesignCheck {
            item: item.clone(),
            key: pr_key(),
            head: "3f9a2c1d4e5f".to_owned(),
        },
        Work::Merge {
            item: item.clone(),
            key: pr_key(),
            order: MergeOrder {
                pr: PrNodeId::new("PR_1"),
                head: "3f9a2c1d4e5f".to_owned(),
                method: crate::domain::pr_facts::MergeMethod::Squash,
                settings: crate::domain::flow::FollowSettings::defaults(),
                bound: None,
                merge_ask: true,
                without_reviewer: false,
            },
        },
        Work::Claim {
            item: item.clone(),
            key: key(),
            beside: crate::domain::claim::BesideOthers::Ask,
        },
        Work::MoveDone {
            item: item.clone(),
            key: key(),
        },
        Work::MoveReview {
            item: item.clone(),
            key: key(),
        },
        Work::CloseIssue {
            item: item.clone(),
            key: key(),
            comment: None,
        },
        Work::ReadYourPart {
            item: item.clone(),
            key: key(),
        },
        Work::Split(crate::domain::split::SplitOrder {
            item: item.clone(),
            parent: key(),
            title: "Read-only key".to_owned(),
            body: "Part of #15".to_owned(),
        }),
        Work::ReadUmbrella {
            item: item.clone(),
            key: key(),
        },
        Work::ClassifyAgain {
            item: item.clone(),
            key: key(),
        },
        Work::ReadWindows { repo: repo.clone() },
        Work::ReadSetup { repo: repo.clone() },
        Work::ReadFlowFile {
            repo: repo.clone(),
            known: Some("3f9a2c1d".to_owned()),
            after: None,
        },
        Work::WakeAt { at: now() },
        Work::CleanUp {
            item: item.clone(),
            name: WorkerName::new("gh-15").unwrap(),
            id: None,
            base: Base::PrHead("3f9a2c1d4e5f".to_owned()),
            force: false,
        },
        Work::PurgeLog {
            item: item.clone(),
            host: None,
            repo: repo.clone(),
            name: WorkerName::new("gh-15").unwrap(),
            session_ids: vec!["s1".to_owned()],
        },
        Work::ReviewPlan {
            item: item.clone(),
            round: 1,
        },
        Work::RunChecks {
            item: item.clone(),
            sha: "3f9a2c1".to_owned(),
            round: 0,
        },
        Work::RunReview {
            item: item.clone(),
            sha: "3f9a2c1d4e5f".to_owned(),
            round: 0,
            known: None,
        },
        Work::Push {
            item: item.clone(),
            sha: "3f9a2c1".to_owned(),
            expect: None,
            onto: "worktree-gh-15".to_owned(),
        },
        Work::OpenPr {
            item: item.clone(),
            repo: repo.clone(),
            key: Some(key()),
            branch: "worktree-gh-15".to_owned(),
            base: None,
            title: "Sort the list".to_owned(),
            body: "It sorts.".to_owned(),
            ai: None,
        },
        Work::StartCi {
            item: item.clone(),
            key: pr_key(),
            pr: crate::domain::PrNodeId::new("PR_31".to_owned()),
            head: "3f9a2c1d4e5f".to_owned(),
        },
        Work::ReadBranch {
            item: item.clone(),
            repo: repo.clone(),
            branch: "worktree-gh-15".to_owned(),
        },
        Work::DeleteBranch {
            item: item.clone(),
            repo: repo.clone(),
            branch: "worktree-gh-15".to_owned(),
            head: "3f9a2c1d4e5f".to_owned(),
        },
        Work::FetchBase {
            item: item.clone(),
            repo: repo.clone(),
            base: "main".to_owned(),
            head: "3f9a2c1d4e5f".to_owned(),
        },
        Work::PushShots {
            item: item.clone(),
            key: pr_key(),
            head: "worktree-gh-15".to_owned(),
            title: "Sort the list".to_owned(),
            body: "![After](shot:after.png)".to_owned(),
            qa: Vec::new(),
        },
        Work::ReadLogs {
            item: item.clone(),
            key: pr_key(),
        },
        Work::HoldCard {
            item: item.clone(),
            key: key(),
            why: "blocked by #7".to_owned(),
        },
        Work::Reply {
            item: item.clone(),
            thread: ThreadId::new("PRRT_1"),
            body: "Done.".to_owned(),
        },
        Work::RunOwnCommand {
            item: item.clone(),
            step: crate::domain::OwnStepId::new("o1").unwrap(),
            sha: "3f9a2c1d4e5f".to_owned(),
        },
        Work::AskFreshAgent {
            item: item.clone(),
            step: crate::domain::OwnStepId::new("o2").unwrap(),
            sha: Some("3f9a2c1d4e5f".to_owned()),
        },
        Work::RunOwnReview {
            item: item.clone(),
            step: crate::domain::OwnStepId::new("o3").unwrap(),
            sha: "3f9a2c1d4e5f".to_owned(),
        },
        Work::ReadChanges {
            item: item.clone(),
            head: "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5".to_owned(),
        },
        Work::QuickRead {
            item: item.clone(),
            head: "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5".to_owned(),
            host: crate::domain::HostName::new("Laptop").unwrap(),
        },
        Work::DropPrRef {
            item: item.clone(),
            repo: RepoName::new("acme/api").unwrap(),
            n: 482,
        },
        Work::DeepReview {
            item: item.clone(),
            head: "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5".to_owned(),
            worker: crate::domain::worker::WorkerName::new("gh-482-deep").unwrap(),
            reviewers: Vec::new(),
            runs_code: true,
        },
        Work::SubmitReview {
            item,
            key: pr_key(),
            pr: PrNodeId::new("PR_acme_demo_31"),
            commit: "3131313131313131313131313131313131313131".to_owned(),
            event: crate::domain::review_write::ReviewEvent::Approve,
            body: "Looks right.".to_owned(),
            threads: Vec::new(),
            draft: false,
        },
    ];
    samples
}

/// The kind of `work`: exhaustive, so a new kind needs a row in the Pause table.
fn kind(work: &Work) -> &'static str {
    match work {
        Work::Rate { .. } => "rate",
        Work::ReadRequest { .. } => "readRequest",
        Work::Trust { .. } => "trust",
        Work::CloneRepo { .. } => "cloneRepo",
        Work::TrustAtConnect { .. } => "trustAtConnect",
        Work::ReadAccess { .. } => "readAccess",
        Work::Dispatch { .. } => "dispatch",
        Work::Stop { .. } => "stop",
        Work::Resume { .. } => "resume",
        Work::Relay { .. } => "relay",
        Work::Tail { .. } => "tail",
        Work::Serve { .. } => "serve",
        Work::ServeQa { .. } => "serveQa",
        Work::StopQa { .. } => "stopQa",
        Work::Qa { .. } => "qa",
        Work::RunQa { .. } => "runQa",
        Work::RunDeepQa { .. } => "runDeepQa",
        Work::CheckQaReady { .. } => "checkQaReady",
        Work::ReadReport { .. } => "readReport",
        Work::Comment { .. } => "comment",
        Work::CreateIssues { .. } => "createIssues",
        Work::FindIssues { .. } => "findIssues",
        Work::ReadDepends { .. } => "readDepends",
        Work::ReadBlocker { .. } => "readBlocker",
        Work::Hold(_) => "hold",
        Work::CheckHold { .. } => "checkHold",
        Work::ReadPr { .. } => "readPr",
        Work::Resolve { .. } => "resolve",
        Work::RequestReviews { .. } => "requestReviews",
        Work::DesignCheck { .. } => "designCheck",
        Work::Merge { .. } => "merge",
        Work::Claim { .. } => "claim",
        Work::MoveDone { .. } => "moveDone",
        Work::MoveReview { .. } => "moveReview",
        Work::CatchUpCard { .. } => "catchUpCard",
        Work::CloseIssue { .. } => "closeIssue",
        Work::ReadUmbrella { .. } => "readUmbrella",
        Work::ReadYourPart { .. } => "readYourPart",
        Work::Split(_) => "split",
        Work::ClassifyAgain { .. } => "classifyAgain",
        Work::ReadWindows { .. } => "readWindows",
        Work::ReadSetup { .. } => "readSetup",
        Work::ReadFlowFile { .. } => "readFlowFile",
        Work::WakeAt { .. } => "wakeAt",
        Work::CleanUp { .. } => "cleanUp",
        Work::PurgeLog { .. } => "purgeLog",
        Work::ReviewPlan { .. } => "reviewPlan",
        Work::RunChecks { .. } => "runChecks",
        Work::RunReview { .. } => "runReview",
        Work::Push { .. } => "push",
        Work::OpenPr { .. } => "openPr",
        Work::EditPr { .. } => "editPr",
        Work::StartCi { .. } => "startCi",
        Work::ReadBranch { .. } => "readBranch",
        Work::DeleteBranch { .. } => "deleteBranch",
        Work::FetchBase { .. } => "fetchBase",
        Work::PushShots { .. } => "pushShots",
        Work::ReadLogs { .. } => "readLogs",
        Work::Reply { .. } => "reply",
        Work::HoldCard { .. } => "holdCard",
        Work::DraftIssue { .. } => "draftIssue",
        Work::CreateIssue { .. } => "createIssue",
        Work::CreateTakeOverIssue { .. } => "createTakeOverIssue",
        Work::RunOwnCommand { .. } => "runOwnCommand",
        Work::AskFreshAgent { .. } => "askFreshAgent",
        Work::RunOwnReview { .. } => "runOwnReview",
        Work::ReadChanges { .. } => "readChanges",
        Work::QuickRead { .. } => "quickRead",
        Work::DeepReview { .. } => "deepReview",
        Work::DropPrRef { .. } => "dropPrRef",
        Work::SubmitReview { .. } => "submitReview",
    }
}

/// The samples of the kinds `kinds`.
fn of_kinds(kinds: &[&str]) -> Vec<Work> {
    let found: Vec<Work> = samples()
        .into_iter()
        .filter(|work| kinds.contains(&kind(work)))
        .collect();
    let named: BTreeSet<&str> = found.iter().map(kind).collect();
    assert_eq!(named.len(), kinds.len(), "a sample of each: {kinds:?}");
    found
}

/// Each sample of `kinds` held (`true`) or passing.
fn assert_table(kinds: &[&str], held: bool) {
    for work in of_kinds(kinds) {
        assert_eq!(held_while_paused(&work), held, "{work:?}");
    }
}

// The table, a test per row.

#[test]
fn a_start_waits_while_paused() {
    assert_table(&["dispatch"], true);
    assert!(
        held_while_paused(&stop_then(Some(dispatch()))),
        "an escalation's stop and start"
    );
}

#[test]
fn an_allow_passes_while_paused() {
    assert_table(&["relay"], false);
    let mut allow = resume_with("allowed: npm install");
    if let Work::Resume { rule, .. } = &mut allow {
        *rule = Some(Grant::Rules(vec!["Bash(npm install)".to_owned()]));
    }
    let mut message = resume_with("");
    if let Work::Resume { docs, .. } = &mut message {
        docs.push(id("1793534400200-message-m"));
    }
    for work in [
        allow.clone(),
        stop_then(Some(allow)),
        message,
        resume_with("denied: rm -rf"),
        resume_with("Yes, sort by name."),
        resume_with("QA1 PASS"),
    ] {
        assert!(!held_while_paused(&work), "{work:?}");
    }
}

#[test]
fn a_fix_round_waits_while_paused() {
    let texts = [
        crate::domain::checks::fix_text("npm test", "3f9a2c1", Some(1), "line"),
        crate::domain::checks::commit_text("1111222233334", "3f9a2c1", &[]),
        crate::domain::review::fix_text("3f9a2c1d4e5f", &[]),
        crate::domain::checks::qa_serve_text("3f9a2c1d4e5f", 5174),
        crate::domain::plan_review::revise_text(1, &["Name the files.".to_owned()]),
        crate::domain::planner::shorten_text(180, 120),
        "fix: PR #31 at 3f9a2c1d4e5f: checks failed.".to_owned(),
    ];
    for text in texts {
        assert!(held_while_paused(&resume_with(&text)), "{text}");
        assert!(
            held_while_paused(&stop_then(Some(resume_with(&text)))),
            "{text}"
        );
    }
}

#[test]
fn a_steps_next_work_waits_while_paused() {
    assert_table(
        &[
            "runChecks",
            "runReview",
            "reviewPlan",
            "qa",
            "serve",
            "serveQa",
            "designCheck",
            "rate",
            "classifyAgain",
            "readSetup",
            "draftIssue",
            "quickRead",
            "deepReview",
        ],
        true,
    );
}

/// Bounded resources, Task 11: the stop of the engine's QA server passes the pause, the usage
/// hold and the write guard; the Worker side runs it.
#[test]
fn a_qa_servers_stop_passes_the_pause_the_usage_hold_and_the_guard() {
    use crate::domain::rules::usage_hold::one_shot_call;
    assert_table(&["stopQa"], false);
    for work in of_kinds(&["stopQa"]) {
        assert!(!one_shot_call(&work), "{work:?}");
        assert!(!work.held_by_the_guard(), "{work:?}");
        assert!(work.runs_a_worker(), "{work:?}");
    }
    for work in of_kinds(&["serveQa"]) {
        assert!(!one_shot_call(&work), "{work:?}");
        assert!(work.held_by_the_guard(), "{work:?}");
        assert!(work.runs_a_worker(), "{work:?}");
    }
}

/// Issue #84: the QA readiness check is a read: neither the pause, the usage hold nor the write
/// guard holds it; it reads the Worker's worktree, so the Worker side runs it.
#[test]
fn a_qa_readiness_check_passes_the_pause_the_usage_hold_and_the_guard() {
    use crate::domain::rules::usage_hold::one_shot_call;
    assert_table(&["checkQaReady"], false);
    for work in of_kinds(&["checkQaReady"]) {
        assert!(!one_shot_call(&work), "{work:?}");
        assert!(!work.held_by_the_guard(), "{work:?}");
        assert!(work.runs_a_worker(), "{work:?}");
    }
}

/// Issue #67: the automated QA run is held as the QA author's call is: by the pause, the usage
/// hold and the write guard; a paid call the executor runs, which takes no agent place.
#[test]
fn an_automated_qa_run_waits_as_the_qa_author_does() {
    use crate::domain::rules::usage_hold::one_shot_call;
    assert_table(&["runQa"], true);
    for work in of_kinds(&["runQa", "qa"]) {
        assert!(one_shot_call(&work), "{work:?}");
        assert!(work.held_by_the_guard(), "{work:?}");
        assert!(work.runs_a_worker(), "{work:?}");
    }
    let [run] = &of_kinds(&["runQa"])[..] else {
        unreachable!()
    };
    assert_eq!(
        super::super::pause::the_step_that_waits(run),
        Some("runs automated QA")
    );
}

/// P4 Task 5 (the plan's table of new `Work`): an own step's command, fresh agent and review
/// wait while paused, and so does its `step:` message to the session.
#[test]
fn an_own_steps_work_waits_while_paused() {
    assert_table(&["runOwnCommand", "askFreshAgent", "runOwnReview"], true);
    let step = resume_with("step: Docs: Update the docs.");
    assert!(held_while_paused(&step));
    assert!(held_while_paused(&stop_then(Some(step))));
}

/// P4 Task 5 (the plan's table of new `Work`): above the usage hold a fresh agent and a review
/// own step wait (paid one-shot calls), a command does not; none takes an agent place, and the
/// write guard holds the paid calls only (the rules write "would …" instead).
#[test]
fn an_own_steps_work_rows() {
    use crate::domain::rules::usage_hold::one_shot_call;
    for work in of_kinds(&["runOwnCommand", "askFreshAgent", "runOwnReview"]) {
        let paid = !matches!(work, Work::RunOwnCommand { .. });
        assert_eq!(one_shot_call(&work), paid, "{work:?}");
        assert_eq!(work.held_by_the_guard(), paid, "{work:?}");
        assert!(work.runs_a_worker(), "handed to the executor: {work:?}");
        assert!(
            !matches!(work, Work::Dispatch { .. } | Work::Resume { .. }),
            "no agent place: {work:?}"
        );
    }
}

#[test]
fn a_write_to_the_code_host_waits_while_paused() {
    assert_table(
        &[
            "push",
            "openPr",
            "startCi",
            "submitReview",
            "merge",
            "claim",
            "moveDone",
            "moveReview",
            "closeIssue",
            "comment",
            "hold",
            "resolve",
            "requestReviews",
            "reply",
            "deleteBranch",
            "trust",
            "holdCard",
            "createIssue",
            "createIssues",
            "split",
        ],
        true,
    );
}

#[test]
fn a_worktree_change_waits_while_paused() {
    assert_table(&["cleanUp", "fetchBase", "pushShots"], true);
    let clean_up = of_kinds(&["cleanUp"]).remove(0);
    assert!(
        held_while_paused(&stop_then(Some(clean_up))),
        "the stop before a clean up"
    );
}

/// User-flow P5, D11 (the new Work's table): a clone passes the pause and runs under the write
/// guard (a read of the code host), and no usage hold holds it; the trust at a connect the user
/// made passes the pause, and the guard holds it as it holds the trust write.
#[test]
fn clone_passes_the_pause_and_the_write_guard() {
    use crate::domain::rules::usage_hold::one_shot_call;
    assert_table(&["cloneRepo", "trustAtConnect"], false);
    for work in of_kinds(&["cloneRepo", "trustAtConnect"]) {
        let clone = matches!(work, Work::CloneRepo { .. });
        assert_eq!(work.held_by_the_guard(), !clone, "{work:?}");
        assert!(!work.runs_a_worker(), "{work:?}");
        assert!(!one_shot_call(&work), "{work:?}");
    }
}

/// User-flow P5, D13 (the new Work's table): the push right's read at a connect passes the
/// pause and runs under the write guard (a read of the code host); it takes no agent place and
/// no usage hold.
#[test]
fn the_push_right_read_passes_the_pause_and_the_write_guard() {
    use crate::domain::rules::usage_hold::one_shot_call;
    assert_table(&["readAccess"], false);
    for work in of_kinds(&["readAccess"]) {
        assert!(!work.held_by_the_guard(), "{work:?}");
        assert!(!work.runs_a_worker(), "{work:?}");
        assert!(!one_shot_call(&work), "{work:?}");
    }
}

#[test]
fn a_stop_passes_while_paused() {
    assert!(!held_while_paused(&stop_then(None)), "the user's own stop");
    assert_table(
        &[
            "tail",
            "readRequest",
            "readReport",
            "findIssues",
            "readDepends",
            "readBlocker",
            "checkHold",
            "readPr",
            "readLogs",
            "readUmbrella",
            "readYourPart",
            "readBranch",
            "readWindows",
            "wakeAt",
            "purgeLog",
            "readFlowFile",
            "readChanges",
            "dropPrRef",
        ],
        false,
    );
}

#[test]
fn every_work_kind_is_in_the_table_and_round_trips_through_the_store() {
    let samples = samples();
    let kinds: BTreeSet<&str> = samples.iter().map(kind).collect();
    assert_eq!(kinds.len(), 67, "one sample of each kind: {kinds:?}");
    for work in samples {
        let stored = serde_json::to_value(&work).unwrap();
        let read: Work = serde_json::from_value(stored.clone()).unwrap();
        assert_eq!(read, work, "{stored}");
    }
    let nested = stop_then(Some(resume_with("fix: the review")));
    let read: Work = serde_json::from_value(serde_json::to_value(&nested).unwrap()).unwrap();
    assert_eq!(read, nested);
}

#[test]
fn a_pause_stored_before_task_5_loads_holding_nothing() {
    let paused: Paused = serde_json::from_value(json!({"at": NOW})).unwrap();
    assert!(paused.held.is_empty() && paused.before.is_empty());
    let written = serde_json::to_value(&paused).unwrap();
    assert_eq!(
        written,
        json!({"at": NOW}),
        "nothing engine-only written while empty"
    );
}

// Pause and Resume.

fn paused(mut state: HudState) -> HudState {
    state.workspace.paused = Some(Paused {
        at: now(),
        held: Vec::new(),
        before: BTreeMap::new(),
    });
    state
}

fn held(state: &HudState) -> &[Work] {
    &state.workspace.paused.as_ref().expect("paused").held
}

fn next_of<'a>(state: &'a HudState, item: &str) -> Option<&'a str> {
    state.items[&item_id(item)].next.as_deref()
}

/// `doc` taken on `state` with `inbox`: its patch.
fn command_taken(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    kind: &str,
    item: Option<&str>,
) -> Patch {
    let (doc_id, doc) = command(kind, item);
    taken_patch(state, inbox, &doc_id, &doc)
}

fn note(patch: &Patch) -> Option<&str> {
    note_of_any(patch.inbox.values().next().expect("taken"))
}

#[test]
fn pause_commits_paused() {
    let (state, inbox) = past_gate();

    let patch = command_taken(&state, &inbox, "pause", None);

    let after = patch.state.as_ref().expect("paused");
    let pause = after.workspace.paused.as_ref().unwrap();
    assert_eq!(pause.at, now());
    assert_eq!(note(&patch), None);
    // The commit's own dispatch is the first work the pause holds.
    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    assert!(pause.held.iter().all(held_while_paused));
}

#[test]
fn a_second_pause_is_a_no_op_with_a_note() {
    let (state, inbox) = past_gate();
    let state = paused(state);
    let mut later = state.clone();
    later.workspace.paused.as_mut().unwrap().at = at("2026-11-01T11:00:00.000Z");

    let patch = command_taken(&later, &inbox, "pause", None);

    assert_eq!(note(&patch), Some(ALREADY_PAUSED));
    let after = patch.state.unwrap_or(later);
    assert_eq!(
        after.workspace.paused.as_ref().unwrap().at,
        at("2026-11-01T11:00:00.000Z"),
        "the first pause stands"
    );
    assert!(
        patch.work.iter().all(|work| !held_while_paused(work)),
        "{:?}",
        patch.work
    );
}

#[test]
fn a_resume_while_not_paused_is_a_no_op_with_a_note() {
    let (state, inbox) = past_gate();

    let patch = command_taken(&state, &inbox, "resume", None);

    assert_eq!(note(&patch), Some(NOT_PAUSED));
    assert_eq!(patch.state.unwrap_or(state).workspace.paused, None);
}

/// `past_gate()` paused, then its dispatch (a Settled): both starts held.
fn starts_held() -> (HudState, BTreeMap<InboxId, InboxDoc>, Patch) {
    let (state, inbox) = past_gate();
    let state = paused(state);
    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    (patch.state.clone().unwrap(), inbox, patch)
}

#[test]
fn the_dispatch_while_paused_starts_nothing() {
    let (after, _, patch) = starts_held();

    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    assert!(
        patch.work.iter().all(|work| !held_while_paused(work)),
        "{:?}",
        patch.work
    );
    let starts: Vec<&str> = held(&after)
        .iter()
        .filter_map(|work| match work {
            Work::Dispatch { item, .. } => Some(item.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(starts, ["acme-demo-15", "acme-demo-16"]);
    assert_eq!(
        next_of(&after, "acme-demo-15"),
        Some(format!("{PAUSED_LEAD}starts after Resume").as_str())
    );
}

#[test]
fn resume_sends_each_held_work_once_in_order() {
    let (state, inbox, _) = starts_held();
    let order = held(&state).to_vec();
    assert!(
        order
            .iter()
            .any(|work| matches!(work, Work::Dispatch { .. }))
    );
    let before = state.workspace.paused.as_ref().unwrap().before.clone();

    let patch = command_taken(&state, &inbox, "resume", None);

    assert_eq!(
        &patch.work[..order.len()],
        order.as_slice(),
        "the held work first, in order"
    );
    for work in &order {
        assert_eq!(
            patch.work.iter().filter(|sent| *sent == work).count(),
            1,
            "once: {work:?}"
        );
    }
    let after = patch.state.unwrap();
    assert_eq!(after.workspace.paused, None);
    for (item, was) in before {
        assert_eq!(after.items[&item].next, was, "{item}'s next put back");
    }
    // A second Resume sends nothing.
    let again = command_taken(&after, &inbox, "resume", None);
    assert_eq!(again.work, Vec::<Work>::new());
    assert_eq!(note(&again), Some(NOT_PAUSED));
}

#[test]
fn a_result_while_paused_holds_the_work_it_makes() {
    let (state, inbox) = running_checked();
    let state = paused(state);

    let patch = apply_at(&state, &inbox, &ready("3f9a2c1")).unwrap();

    assert!(
        patch
            .work
            .iter()
            .all(|work| !matches!(work, Work::RunChecks { .. })),
        "{:?}",
        patch.work
    );
    let after = patch.state.unwrap();
    assert!(
        held(&after)
            .iter()
            .any(|work| matches!(work, Work::RunChecks { .. }))
    );
    assert_eq!(
        next_of(&after, ITEM),
        Some(format!("{PAUSED_LEAD}runs the checks after Resume").as_str())
    );

    // Resume: the checks run, the `next` the rule wrote is back, and their result goes on.
    let resumed = command_taken(&after, &inbox, "resume", None);
    assert!(
        resumed
            .work
            .iter()
            .any(|work| matches!(work, Work::RunChecks { .. }))
    );
    let after = resumed.state.unwrap();
    let (checked, _) = checking();
    assert_eq!(next_of(&after, ITEM), next_of(&checked, ITEM));
    let passed = apply_at(&after, &inbox, &ran("3f9a2c1", ChecksResult::Passed)).unwrap();
    assert!(!passed.work.is_empty(), "the publish goes on");
}

#[test]
fn a_fix_round_made_while_paused_waits() {
    let (state, inbox) = checking();
    let state = paused(state);

    let patch = apply_at(&state, &inbox, &ran("3f9a2c1", failed("boom"))).unwrap();

    assert!(
        patch.work.iter().all(|work| !held_while_paused(work)),
        "{:?}",
        patch.work
    );
    let after = patch.state.unwrap();
    assert!(held(&after).iter().any(held_while_paused));
    assert_eq!(
        next_of(&after, ITEM),
        Some(format!("{PAUSED_LEAD}sends the fix round after Resume").as_str())
    );
}

#[test]
fn an_answer_while_paused_relays_at_once() {
    let (state, inbox, qid) = decided_on("allow");
    let state = paused(state);

    let Some(Taking::Taken(patch)) = take_in(&state, &inbox, &inbox[&id(APPROVAL)]) else {
        panic!("taken");
    };

    assert_eq!(
        patch.work,
        vec![Work::Relay {
            item: item_id(ITEM),
            question: qid,
            inbox: id(APPROVAL),
            decision: Decision::Allow,
        }]
    );
}

#[test]
fn a_merge_answer_merges_after_resume() {
    let (state, inbox) = in_review();
    let ready = open_case("ready to merge");
    let state = paused(state);

    let (asked, inbox, taken) = answered(&state, &inbox, &ready, "Merge now");
    assert!(merge_of(&taken.work).is_none());
    let read = apply_at(&asked, &inbox, &open(ready.clone())).unwrap();

    assert!(merge_of(&read.work).is_none(), "{:?}", read.work);
    let after = read.state.unwrap();
    assert!(merge_of(held(&after)).is_some());
    assert_eq!(
        next_of(&after, ITEM),
        Some(format!("{PAUSED_LEAD}merges after Resume").as_str())
    );
    // Another read while paused holds no second merge.
    let again = apply_at(&after, &inbox, &open(ready)).unwrap();
    let again = again.state.unwrap_or(after);
    assert_eq!(
        held(&again)
            .iter()
            .filter(|work| matches!(work, Work::Merge { .. }))
            .count(),
        1
    );

    let resumed = command_taken(&again, &inbox, "resume", None);
    assert!(merge_of(&resumed.work).is_some(), "{:?}", resumed.work);
}

/// `dispatched_state()` with acme-demo-15's start failed: blocked, its rating kept.
fn start_failed() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = dispatched_state();
    let patch = apply_at(
        &state,
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::StartFailed {
                reason: "no session".to_owned(),
            },
        ),
    )
    .unwrap();
    (patch.state.unwrap(), inbox)
}

#[test]
fn a_retry_while_paused_waits() {
    let (state, inbox) = start_failed();
    let state = paused(state);

    let patch = command_taken(&state, &inbox, "retry", Some(ITEM));

    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    let after = patch.state.unwrap();
    assert!(
        held(&after)
            .iter()
            .any(|work| matches!(work, Work::Dispatch { item, .. } if item.as_str() == ITEM))
    );
    assert_eq!(
        next_of(&after, ITEM),
        Some(format!("{PAUSED_LEAD}starts after Resume").as_str())
    );
}

#[test]
fn a_skip_while_paused_drops_the_items_held_work() {
    let (state, inbox, _) = starts_held();
    assert!(
        held(&state)
            .iter()
            .any(|work| work.item() == Some(&item_id(ITEM)))
    );

    let patch = command_taken(&state, &inbox, "skip", Some(ITEM));

    let after = patch.state.unwrap();
    assert!(
        held(&after)
            .iter()
            .all(|work| work.item() != Some(&item_id(ITEM)))
    );
    let resumed = command_taken(&after, &inbox, "resume", None);
    assert!(
        resumed
            .work
            .iter()
            .all(|work| work.item() != Some(&item_id(ITEM))),
        "{:?}",
        resumed.work
    );
}

#[test]
fn a_restarts_resend_of_a_held_start_is_held_once() {
    let (state, inbox, _) = starts_held();
    let count = held(&state).len();

    // The Board commit after a restart hands out each start in flight again (`orphans`).
    let patch = apply_at(
        &state,
        &inbox,
        &resumed(
            vec![row("acme/demo", 15), row("acme/demo", 16)],
            &[("acme-demo-15", "h1"), ("acme-demo-16", "h2")],
        ),
    );

    let after = patch
        .as_ref()
        .and_then(|patch| patch.state.clone())
        .unwrap_or(state);
    assert!(
        patch
            .iter()
            .flat_map(|patch| &patch.work)
            .all(|work| !held_while_paused(work)),
        "{patch:?}"
    );
    assert_eq!(held(&after).len(), count, "{:?}", held(&after));
}

// Stop the agent (board 6.6).

#[test]
fn stop_the_agent_blocks_with_retry() {
    let (state, inbox) = running();

    let patch = command_taken(&state, &inbox, "stopAgent", Some(ITEM));

    assert_eq!(patch.work, vec![stop_then(None)]);
    assert_eq!(note(&patch), None);
    let after = patch.state.unwrap();
    let item = &after.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.next.as_deref(), Some(STOPPED_BY_YOU));
    assert_eq!(item.worker.as_ref().unwrap().state, WorkerState::Failed);
    assert_eq!(
        lines_of(&after, ITEM, &format!("blocked: {STOPPED_BY_YOU}")),
        1
    );

    let retried = command_taken(&after, &inbox, "retry", Some(ITEM));
    assert_eq!(note(&retried), None, "{:?}", retried.inbox);
    assert!(!retried.work.is_empty(), "the Retry starts it again");
}

#[test]
fn a_stop_while_paused_stops_at_once() {
    let (state, inbox) = running();
    let state = paused(state);

    let patch = command_taken(&state, &inbox, "stopAgent", Some(ITEM));

    assert_eq!(patch.work, vec![stop_then(None)]);
}

#[test]
fn stop_the_agent_of_an_item_with_a_pr_blocks_with_retry() {
    let (mut state, inbox) = in_review();
    let worker = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.state = WorkerState::Working;

    let patch = command_taken(&state, &inbox, "stopAgent", Some(ITEM));
    assert_eq!(patch.work, vec![stop_then(None)]);
    let after = patch.state.unwrap();
    assert_eq!(next_of(&after, ITEM), Some(STOPPED_BY_YOU));

    let retried = command_taken(&after, &inbox, "retry", Some(ITEM));
    assert_eq!(note(&retried), None, "{:?}", retried.inbox);
    assert!(!retried.work.is_empty(), "the Retry starts it again");
}

#[test]
fn stop_the_agent_of_a_held_start_drops_the_start() {
    let (state, inbox, _) = starts_held();

    let patch = command_taken(&state, &inbox, "stopAgent", Some(ITEM));

    assert!(patch.work.is_empty(), "no row to stop: {:?}", patch.work);
    let after = patch.state.unwrap();
    assert!(
        held(&after)
            .iter()
            .all(|work| work.item() != Some(&item_id(ITEM)))
    );
    assert_eq!(next_of(&after, ITEM), Some(STOPPED_BY_YOU));
}

/// Issue #132: a Worker whose turn ended (`done`) leaves its session idle but alive. Stop the
/// agent stops that session and leaves the Item as it is: it is not blocked, its Worker stays
/// `done` (its PR goes on), and one history line says so.
#[test]
fn stop_the_agent_of_a_done_worker_stops_its_idle_session_only() {
    let (mut state, inbox) = in_review();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Done;

    let patch = command_taken(&state, &inbox, "stopAgent", Some(ITEM));

    assert_eq!(patch.work, vec![stop_then(None)]);
    assert_eq!(note(&patch), None);
    let after = patch.state.unwrap();
    let item = &after.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::InReview);
    assert_eq!(item.worker.as_ref().unwrap().state, WorkerState::Done);
    assert_eq!(lines_of(&after, ITEM, "stopped the idle agent session"), 1);
}

#[test]
fn stop_the_agent_of_an_item_with_no_agent_is_noted() {
    let (state, inbox) = past_gate();

    let patch = command_taken(&state, &inbox, "stopAgent", Some(ITEM));

    assert_eq!(note(&patch), Some(NO_AGENT_RUNS));
    assert!(
        patch
            .work
            .iter()
            .all(|work| !matches!(work, Work::Stop { .. }))
    );
    let after = patch.state.unwrap_or(state);
    assert_ne!(next_of(&after, ITEM), Some(STOPPED_BY_YOU));
}

/// The HUD reads the pause's lead and Stop the agent's words from the shared
/// `fixtures/hud-lines.json` (the banner's count, the fake engine).
#[test]
fn the_pause_words_are_the_huds() {
    let lines: Value =
        serde_json::from_str(include_str!("../../../../../fixtures/hud-lines.json")).unwrap();
    assert_eq!(lines["paused"], PAUSED_LEAD);
    assert_eq!(lines["stoppedByYou"], STOPPED_BY_YOU);
}

// What reads an Item while its step is held.

/// The work among `work` that sends a fix round to the Worker (a resume, or one after a stop).
fn fix_rounds(work: &[Work]) -> usize {
    work.iter()
        .filter(|work| {
            let resume = match work {
                Work::Stop {
                    then: Some(then), ..
                } => then.as_ref(),
                other => other,
            };
            matches!(resume, Work::Resume { text, .. } if text.starts_with("fix:"))
        })
        .count()
}

#[test]
fn a_poll_while_a_fix_round_waits_changes_nothing_and_resume_sends_it_once() {
    let (state, inbox) = checking();
    let state = paused(state);
    let held_fix = apply_at(&state, &inbox, &ran("3f9a2c1", failed("boom")))
        .unwrap()
        .state
        .unwrap();
    let before = held_fix.items[&item_id(ITEM)].clone();

    // The agents poll reads the Worker's ended row again: its turn ended at the checks.
    let polled = apply_at(
        &held_fix,
        &inbox,
        &polled(
            ended_row(),
            "Title: Sort the list\n\nIt sorts by name.\nREADY: 3f9a2c1",
            None,
        ),
    );
    let after = polled
        .as_ref()
        .and_then(|patch| patch.state.clone())
        .unwrap_or_else(|| held_fix.clone());
    let item = &after.items[&item_id(ITEM)];
    assert_eq!(item.class, before.class, "not blocked by the poll");
    assert_eq!(item.next, before.next);
    assert!(
        polled
            .iter()
            .flat_map(|patch| &patch.work)
            .all(|work| !held_while_paused(work)),
        "{polled:?}"
    );

    let resumed = command_taken(&after, &inbox, "resume", None);
    assert_eq!(fix_rounds(&resumed.work), 1, "{:?}", resumed.work);
}

#[test]
fn a_start_held_for_hours_is_not_over_time_once_it_lands() {
    let (state, inbox, _) = starts_held();
    let later = at("2026-11-01T18:00:00.000Z");
    let resumed = in_context(&later, &[], |ctx| {
        let (doc_id, doc) = command("resume", None);
        let mut docs = inbox.clone();
        docs.insert(doc_id.clone(), doc.clone());
        match take(&state, &docs, &doc_id, &doc, ctx, BoardCommit::Landed) {
            Some(Taking::Taken(patch)) => patch,
            other => panic!("{other:?}"),
        }
    });
    assert_eq!(dispatches(&resumed).len(), 2, "{:?}", resumed.work);
    let resumed = resumed.state.unwrap();
    let landed = in_context(&later, &[], |ctx| {
        apply(&resumed, &inbox, &started(ITEM, false), ctx)
    })
    .unwrap()
    .state
    .unwrap();
    let minute_on = at("2026-11-01T18:01:00.000Z");
    let poll = in_context(&minute_on, &[], |ctx| {
        apply(
            &landed,
            &inbox,
            &polled(
                row_of("running", Some("busy"), None),
                "Working on it.",
                None,
            ),
            ctx,
        )
    });
    let work: Vec<&Work> = poll.iter().flat_map(|patch| &patch.work).collect();
    assert!(
        work.iter()
            .all(|work| !matches!(work, Work::Dispatch { .. } | Work::Stop { .. })),
        "no escalation: {work:?}"
    );
    let after = poll.and_then(|patch| patch.state).unwrap_or(landed);
    assert_eq!(
        after.items[&item_id(ITEM)].worker.as_ref().unwrap().state,
        WorkerState::Working
    );
}

#[test]
fn a_held_github_write_keeps_the_line_the_rules_read() {
    let (state, _) = past_gate();
    let mut state = paused(state);
    state.items.get_mut(&item_id(ITEM)).unwrap().next =
        Some(crate::domain::hold::PUTTING_ON_HOLD.to_owned());
    let hold = of_kinds(&["hold"]).remove(0);

    let patch = crate::domain::rules::held_out(
        &state,
        &BTreeMap::new(),
        &now(),
        Patch {
            work: vec![hold.clone()],
            ..Patch::default()
        },
    );

    let after = patch.state.unwrap();
    assert_eq!(held(&after), [hold]);
    assert_eq!(
        next_of(&after, ITEM),
        Some(crate::domain::hold::PUTTING_ON_HOLD),
        "the On Hold line still holds its start"
    );
}

#[test]
fn a_close_while_paused_sends_no_start_nor_claim_at_resume() {
    let (state, inbox, _) = starts_held();
    assert!(
        held(&state)
            .iter()
            .any(|work| matches!(work, Work::Claim { .. }))
    );
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "startAgain": false, "at": NOW, "doneAt": null, "note": null}))
    .unwrap();
    let closed = taken_patch(&state, &inbox, &id("1793534400500-batch-settings-c"), &doc);
    let closed = closed.state.unwrap();

    let resumed = command_taken(&closed, &inbox, "resume", None);

    assert!(
        resumed
            .work
            .iter()
            .all(|work| !matches!(work, Work::Dispatch { .. } | Work::Claim { .. })),
        "{:?}",
        resumed.work
    );
    let after = resumed.state.unwrap();
    for item in ["acme-demo-15", "acme-demo-16"] {
        assert!(
            !next_of(&after, item).is_some_and(|next| next.starts_with(PAUSED_LEAD)),
            "{item}: {:?}",
            next_of(&after, item)
        );
    }
}

#[test]
fn a_skip_of_a_held_restart_still_stops_the_old_row() {
    let (state, inbox) = running();
    let mut state = paused(state);
    state.workspace.paused.as_mut().unwrap().held = vec![stop_then(Some(dispatch()))];
    // The Worker that ran is no longer live: the retry wrote its restart.
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Failed;

    let patch = command_taken(&state, &inbox, "skip", Some(ITEM));

    assert_eq!(patch.work, vec![stop_then(None)]);
    // The skip's clean up (P3 Task 6) changes a worktree: the pause holds it.
    let held_now = held(patch.state.as_ref().unwrap()).to_vec();
    assert!(
        matches!(held_now.as_slice(), [Work::CleanUp { item, .. }] if *item == item_id(ITEM)),
        "{held_now:?}"
    );
}

// Fix round 1.

/// [`samples`] with every optional field filled: what the pinned store holds (M2).
fn filled_samples() -> Vec<Work> {
    use crate::domain::ai_reviewer::AiReviewer;
    use crate::domain::follow::AskAgain;
    use crate::domain::hold::NewIssue;
    use crate::domain::review::{Finding, NotRun, ReviewResult, ReviewerRun, Severity};
    samples()
        .into_iter()
        .map(|mut work| {
            match &mut work {
                Work::RunReview { known, .. } => {
                    *known = Some(ReviewResult {
                        reviewers: vec![
                            ReviewerRun::Ran {
                                name: "sonnet".to_owned(),
                                findings: vec![Finding::new(
                                    Severity::Important,
                                    "src/list.ts",
                                    4,
                                    "sorts twice",
                                )],
                            },
                            ReviewerRun::NotRun(NotRun {
                                name: "codex".to_owned(),
                                reason: "not found".to_owned(),
                            }),
                        ],
                    });
                }
                Work::Resolve { ask_again, .. } => {
                    *ask_again = Some(AskAgain {
                        reviewer: AiReviewer::Copilot,
                        id: Some(ReviewerId::new("BOT_1")),
                        head: "3f9a2c1d4e5f".to_owned(),
                    });
                }
                Work::Hold(order) => {
                    order.new_issue = Some(NewIssue {
                        repo: RepoName::new("acme/api").unwrap(),
                        title: "Blocker".to_owned(),
                        body: "Needs this first.".to_owned(),
                    });
                    order.draft = Some("On Hold until #7 closes.".to_owned());
                }
                Work::Dispatch { kind, port, .. } => {
                    *kind = StartKind::Escalation {
                        reason: "stalled".to_owned(),
                    };
                    *port = Some(5174);
                }
                Work::CloseIssue { comment, .. } => *comment = Some("Done in #31.".to_owned()),
                Work::Push { expect, .. } => *expect = Some("3f9a2c1d4e5f".to_owned()),
                _ => {}
            }
            work
        })
        .collect()
}

/// The store a paused engine of schema 8 wrote, one held piece of each kind with its optional
/// fields filled (M2): pinned, never edited. A change of a stored `Work` that cannot read it
/// would leave a paused user's store unreadable (exit 4).
const PAUSED_STORE: &str = include_str!("../../../../../fixtures/stores/schema-8-paused-held.json");

/// The second pinned store (P3 Task 8): the issue draft's two kinds held, written after the
/// first store was pinned, which stays as it was.
const PAUSED_DRAFT_STORE: &str =
    include_str!("../../../../../fixtures/stores/schema-8-paused-held-draft.json");

/// The kinds the issue draft added after [`PAUSED_STORE`] was pinned.
const DRAFT_KINDS: [&str; 2] = ["draftIssue", "createIssue"];

/// [`filled_samples`] of the kinds the first pinned store holds, or (`draft`) of the issue
/// draft's.
fn pinned_samples(draft: bool) -> Vec<Work> {
    // The own steps' work (P4 Task 5), Make issues' (Task 7) and the flow file's read (Task 11)
    // came after the pinned stores of schema 8, and so did user-flow P5's clone and trust at
    // connect (which the pause never holds), issue #42's umbrella move to review and issue
    // #37's split, issue #67's automated QA run, issue #131's screenshots' push, issue
    // #152's start of CI, bounded resources' QA server (Task 11) and the Review desk's change
    // facts, quick read, PR ref's delete, review send and deep review.
    const OWN_STEP_KINDS: [&str; 23] = [
        "runOwnCommand",
        "askFreshAgent",
        "runOwnReview",
        "createIssues",
        "findIssues",
        "readFlowFile",
        "cloneRepo",
        "trustAtConnect",
        "readAccess",
        "moveReview",
        "readYourPart",
        "split",
        "runQa",
        "checkQaReady",
        "pushShots",
        "startCi",
        "serveQa",
        "stopQa",
        "readChanges",
        "quickRead",
        "dropPrRef",
        "submitReview",
        "deepReview",
    ];
    filled_samples()
        .into_iter()
        .filter(|work| DRAFT_KINDS.contains(&kind(work)) == draft)
        .filter(|work| !OWN_STEP_KINDS.contains(&kind(work)))
        .collect()
}

/// `text`, a pinned store of schema 8, reads its held work as `expected`, and opens whole.
fn assert_pinned(text: &str, expected: &[Work]) {
    let store: Value = serde_json::from_str(text).unwrap();
    assert_eq!(store["schema"], 8);
    // Schema 9 names the hand-off's read `readReport` (P4 Task 7).
    let store = crate::store::p4::migrate_p4(store);
    let paused: Paused =
        serde_json::from_value(store["hud"]["workspace"]["paused"].clone()).unwrap();
    assert_eq!(paused.held, expected, "each piece reads as it was written");
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("store.json"), text).unwrap();
    let store =
        crate::store::Store::open(dir.path(), std::sync::Arc::new(crate::store::SystemClock))
            .unwrap();
    assert_eq!(
        store.state().workspace.paused.as_ref().unwrap().held,
        expected
    );
}

#[test]
fn a_pinned_paused_store_reads_its_held_work() {
    let store: Value = crate::store::p4::migrate_p4(serde_json::from_str(PAUSED_STORE).unwrap());
    let paused: Paused =
        serde_json::from_value(store["hud"]["workspace"]["paused"].clone()).unwrap();
    let kinds: BTreeSet<&str> = paused.held.iter().map(kind).collect();
    assert_eq!(kinds.len(), 42, "{kinds:?}");
    assert_pinned(PAUSED_STORE, &pinned_samples(false));
}

#[test]
fn a_pinned_paused_store_reads_its_held_draft_work() {
    assert_pinned(PAUSED_DRAFT_STORE, &pinned_samples(true));
}

#[test]
fn a_stored_worker_name_that_is_no_name_is_refused() {
    let mut clean_up = serde_json::to_value(of_kinds(&["cleanUp"]).remove(0)).unwrap();
    clean_up["name"] = json!("--help");
    assert!(serde_json::from_value::<Work>(clean_up).is_err());
    let mut rate = serde_json::to_value(&samples()[1]).unwrap();
    rate["subject"]["number"] = json!(0);
    assert!(
        serde_json::from_value::<Work>(rate).is_err(),
        "req-0 is no request"
    );
}

/// M4: the leads a resume that begins a step starts with, pinned: a new step's lead is added
/// here and to the Pause table, never passed unseen.
#[test]
fn the_resume_leads_of_a_step_are_pinned() {
    assert_eq!(
        crate::domain::plan_review::REVISE_LEAD,
        "The plan reviewer asks you to revise your plan"
    );
    assert!(crate::domain::planner::PLAN_SHORTEN.starts_with("Your plan's card fields have "));
    for lead in [
        "fix:",
        "qa-serve:",
        crate::domain::own_step::STEP_LEAD,
        crate::domain::plan_review::REVISE_LEAD,
        "Your plan's card fields have ",
    ] {
        assert!(held_while_paused(&resume_with(lead)), "{lead}");
    }
    // Every text a step's resume is built from leads with one of them.
    for text in [
        crate::domain::checks::fix_text("npm test", "3f9a2c1", Some(1), "line"),
        crate::domain::checks::commit_text("1111222233334", "3f9a2c1", &[]),
        crate::domain::review::fix_text("3f9a2c1d4e5f", &[]),
        crate::domain::checks::qa_serve_text("3f9a2c1d4e5f", 5174),
        crate::domain::plan_review::revise_text(1, &[]),
        crate::domain::planner::shorten_text(180, 120),
    ] {
        assert!(held_while_paused(&resume_with(&text)), "{text}");
    }
}

#[test]
fn stop_the_agent_of_a_waiting_worker_drops_its_card() {
    let (state, mut inbox, qid) = decided_on("allow");
    // The approval is queued, not yet taken; the Worker waits on its permission card.
    let patch = command_taken(&state, &inbox, "stopAgent", Some(ITEM));

    let after = patch.state.clone().unwrap();
    assert!(!after.questions.contains_key(&qid), "its card goes");
    assert_eq!(
        approval_note(&patch),
        Some(STOPPED_BY_YOU),
        "the queued answer is taken"
    );
    inbox.extend(patch.inbox.clone());
    // A later answer to the card resumes nothing.
    let later = approval(&qid, &state.questions[&qid], "deny");
    let doc_id = id("1793534400600-approval-l");
    inbox.insert(doc_id.clone(), later.clone());
    let taking = in_context(&now(), &[], |ctx| {
        take(&after, &inbox, &doc_id, &later, ctx, BoardCommit::Landed)
    });
    let work: Vec<Work> = match taking {
        Some(Taking::Taken(patch)) => patch.work,
        None => Vec::new(),
        other => panic!("{other:?}"),
    };
    assert!(
        work.iter().all(|work| !matches!(
            work,
            Work::Tail { .. } | Work::Resume { .. } | Work::Relay { .. }
        )),
        "{work:?}"
    );
}

/// Ruling R39 (option A): a restart while paused re-sends nothing committed before the pause
/// (a pending `fix:` resume, a start in flight) until Resume; Resume sends each once.
#[test]
fn a_restart_while_paused_resends_nothing_until_resume() {
    // A fix round committed (and sent) before the pause.
    let (state, inbox) = checking();
    let fixing = apply_at(&state, &inbox, &ran("3f9a2c1", failed("boom")))
        .unwrap()
        .state
        .unwrap();
    let state = paused(fixing);

    let resuming =
        crate::domain::rules::resuming_all(&state, &BTreeMap::new(), &now(), false).unwrap();

    assert_eq!(fix_rounds(&resuming.work), 0, "{:?}", resuming.work);
    let after = resuming.state.unwrap();
    assert_eq!(fix_rounds(held(&after)), 1);
    // Its batch's Board commit lands, then Resume: the fix round goes once.
    let mut boarded = after.clone();
    boarded.workspace.last_mut().unwrap().board_awaited = false;
    let resumed = command_taken(&boarded, &inbox, "resume", None);
    assert_eq!(fix_rounds(&resumed.work), 1, "{:?}", resumed.work);
}

/// Fix round 1, I4: a Resume taken before a restart's Board commit sends no start the Board
/// commit's `orphans` sends: one `Dispatch` per Item in all.
#[test]
fn a_resume_before_the_board_commit_starts_each_item_once() {
    let (state, inbox, _) = starts_held();
    // A restart: the boarded batch awaits its Board commit.
    let resuming =
        crate::domain::rules::resuming_all(&state, &BTreeMap::new(), &now(), false).unwrap();
    let restarted = resuming.state.unwrap();
    assert!(restarted.workspace.last().unwrap().board_awaited);

    let resumed = command_taken(&restarted, &inbox, "resume", None);
    let mut starts: Vec<String> = dispatches(&resumed)
        .iter()
        .map(|item| (*item).to_owned())
        .collect();
    let board = apply_at(
        &resumed.state.clone().unwrap(),
        &inbox,
        &resumed_board_of_15_and_16(),
    )
    .unwrap();
    starts.extend(dispatches(&board).iter().map(|item| (*item).to_owned()));

    starts.sort();
    assert_eq!(starts, ["acme-demo-15", "acme-demo-16"]);
}

fn resumed_board_of_15_and_16() -> WorkResult {
    resumed(
        vec![row("acme/demo", 15), row("acme/demo", 16)],
        &[("acme-demo-15", "h1"), ("acme-demo-16", "h2")],
    )
}

/// Fix round 1, I5: a retry while a fix round waits replaces it; Resume sends the escalation,
/// not the stale fix round.
#[test]
fn a_retry_while_a_fix_round_waits_sends_the_escalation_at_resume() {
    let (state, inbox) = checking();
    let state = paused(state);
    let held_fix = apply_at(&state, &inbox, &ran("3f9a2c1", failed("boom")))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(fix_rounds(held(&held_fix)), 1);

    let retried = command_taken(&held_fix, &inbox, "retry", Some(ITEM));
    assert_eq!(note(&retried), None, "{:?}", retried.inbox);
    let after = retried.state.unwrap();
    assert_eq!(fix_rounds(held(&after)), 0, "{:?}", held(&after));

    let resumed = command_taken(&after, &inbox, "resume", None);
    assert_eq!(fix_rounds(&resumed.work), 0, "{:?}", resumed.work);
    assert!(
        resumed.work.iter().any(|work| match work {
            Work::Stop {
                then: Some(then), ..
            } => matches!(then.as_ref(), Work::Dispatch { .. }),
            Work::Dispatch { .. } => true,
            _ => false,
        }),
        "the escalation: {:?}",
        resumed.work
    );
}

/// Ruling P5-R53: a stored `Work::Resume` (the pause, the usage hold and the cards hold one)
/// reads with `orphan` false when the field is missing, as every store written before it does,
/// and writes the field only when true, so a held resume handed out again stays so across a
/// restart and a first hand-out keeps the stored shape it had.
#[test]
fn a_stored_resume_reads_orphan_false_without_the_field_and_keeps_it_when_true() {
    let stored = json!({"work": "resume", "item": "acme-demo-15",
        "sessionId": "session-acme-demo-15", "text": "fix: the review", "since": null,
        "rule": null, "docs": []});
    let read: Work = serde_json::from_value(stored.clone()).unwrap();
    assert!(
        matches!(read, Work::Resume { orphan: false, .. }),
        "{read:?}"
    );
    assert_eq!(
        serde_json::to_value(&read).unwrap(),
        stored,
        "false writes no field"
    );

    let again = Work::Resume {
        item: item_id("acme-demo-15"),
        session_id: "session-acme-demo-15".to_owned(),
        text: "continue".to_owned(),
        since: Some(1_793_534_400_000),
        rule: None,
        docs: Vec::new(),
        orphan: true,
    };
    let written = serde_json::to_value(&again).unwrap();
    assert_eq!(written["orphan"], true);
    assert_eq!(serde_json::from_value::<Work>(written).unwrap(), again);
}

/// The epoch ms of [`NOW`], what `made_at` holds for a record the commit at [`NOW`] makes.
fn made() -> u64 {
    u64::try_from(now().epoch_millis()).unwrap()
}

/// `(name, made_at)` of each record of `state`'s session logs for acme-demo-`n`.
fn records_of(state: &HudState, n: u32) -> Vec<(&str, Option<u64>)> {
    state
        .session_logs
        .iter()
        .filter(|record| record.item.as_str() == format!("acme-demo-{n}"))
        .map(|record| (record.name.as_str(), record.made_at))
        .collect()
}

/// A record of acme-demo-15's Worker whose clean up landed at `cleaned_at`: its purge clock runs.
fn cleaned_record(cleaned_at: u64) -> crate::domain::log_purge::SessionLogs {
    crate::domain::log_purge::SessionLogs {
        item: item_id(ITEM),
        repo: RepoName::new("acme/demo").unwrap(),
        name: "gh-15".to_owned(),
        sessions: vec!["session-acme-demo-15".to_owned()],
        ids: Vec::new(),
        cleaned_at: Some(cleaned_at),
        host: None,
        made_at: Some(1),
        kept_at: None,
        branch: None,
        stages: Vec::new(),
    }
}

/// Bounded resources, Task 2 (I2): a result commit that dispatches leaves the record of each
/// start in the state it commits, made at the commit's time, before any session landed.
#[test]
fn a_result_commit_that_dispatches_records_each_start() {
    let (state, inbox) = past_gate();

    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert_eq!(dispatches(&patch), ["acme-demo-15", "acme-demo-16"]);
    let after = patch.state.unwrap();
    assert_eq!(records_of(&after, 15), [("gh-15", Some(made()))]);
    assert_eq!(records_of(&after, 16), [("gh-16", Some(made()))]);
    assert!(
        after
            .session_logs
            .iter()
            .all(|record| record.sessions.is_empty())
    );
}

/// A take commit that dispatches the batches' Items (a `batchSettings` doc is the whole
/// workspace's: every batch dispatches again, through `dispatch_foci`) records them too.
#[test]
fn a_take_commit_that_dispatches_records_each_start() {
    let (state, inbox) = past_gate();
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "batchSettings", "batch": first_batch(), "newItems": null,
        "close": false, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();

    let patch = taken_patch(&state, &inbox, &id("1793534400500-batch-settings-a"), &doc);

    assert_eq!(dispatches(&patch), ["acme-demo-15", "acme-demo-16"]);
    let after = patch.state.unwrap();
    assert_eq!(records_of(&after, 15), [("gh-15", Some(made()))]);
    assert_eq!(records_of(&after, 16), [("gh-16", Some(made()))]);
}

/// A command's take (a `retry`) hands a start out from a Focus's own view: recorded as well,
/// whatever record the state held.
#[test]
fn a_retry_that_starts_again_records_its_start() {
    let (mut state, inbox) = start_failed();
    state.session_logs.clear();

    let patch = command_taken(&state, &inbox, "retry", Some(ITEM));

    assert_eq!(dispatches(&patch), [ITEM]);
    let after = patch.state.unwrap();
    assert_eq!(records_of(&after, 15), [("gh-15", Some(made()))]);
}

/// A start the pause holds is not made: no record, and the purge clock of the record the
/// Item's Worker already has is not stopped. Resume hands the start out, and then it is
/// recorded: the worktree is made again, so its old clean up no longer stands.
#[test]
fn a_held_start_leaves_no_record_and_keeps_a_running_clock_until_resume_sends_it() {
    let (mut state, inbox) = start_failed();
    state.session_logs = vec![cleaned_record(1_793_534_400_001)];
    let state = paused(state);

    let held_start = command_taken(&state, &inbox, "retry", Some(ITEM));

    assert!(dispatches(&held_start).is_empty(), "{:?}", held_start.work);
    let after = held_start.state.unwrap();
    assert_eq!(
        after.session_logs, state.session_logs,
        "the record is as it was"
    );
    assert_eq!(after.session_logs[0].cleaned_at, Some(1_793_534_400_001));
    assert!(
        held(&after)
            .iter()
            .any(|work| matches!(work, Work::Dispatch { item, .. } if item.as_str() == ITEM))
    );

    let resumed = command_taken(&after, &inbox, "resume", None);

    assert!(dispatches(&resumed).contains(&ITEM), "{:?}", resumed.work);
    let sent = resumed.state.unwrap();
    assert_eq!(sent.session_logs.len(), 1);
    assert_eq!(
        sent.session_logs[0].made_at,
        Some(1),
        "made once, refreshed now"
    );
    assert_eq!(
        sent.session_logs[0].cleaned_at, None,
        "the worktree runs again"
    );
}

/// A paused workspace's dispatch of two new Items records neither start.
#[test]
fn a_paused_dispatch_records_no_start() {
    let (after, _, patch) = starts_held();

    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    assert_eq!(after.session_logs, Vec::new());
}
