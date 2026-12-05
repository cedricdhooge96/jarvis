//! P1 Task 10: the engine publishes the branch (user-flow spec §6.2 step 11): after the checks
//! (and the QA) the push, then the PR's open, its reviewers and the card's move.

use super::*;
use crate::domain::checks::ChecksResult;
use crate::domain::flow_step::FlowStep;
use crate::domain::hold::HoldOutcome;
use crate::domain::pr_merge::BranchDeletion;
use crate::domain::publish::{
    PUBLISH_AGAIN, PUBLISH_HELD, PUSHES, PrOpening, PushOutcome, RemoteBranch,
};
use crate::domain::rules::in_context_guarded;
use crate::domain::{Item, WriteOutcome};
use std::path::PathBuf;

const ITEM: &str = "acme-demo-15";
const SHA: &str = "3f9a2c1";
const BRANCH: &str = "gh-15-sort";
const HEAD: &str = "3f9a2c1d4e5f60718293a4b5c6d7e8f901234567";
const URL: &str = "http://127.0.0.1:4111/sort";
const PR_URL: &str = "https://github.com/acme/demo/pull/40";

pub(super) fn ready(sha: &str) -> WorkResult {
    polled(
        ended_row(),
        &format!("Title: Sort the list\n\nIt sorts by name.\nREADY: {sha}"),
        None,
    )
}

fn push() -> Work {
    Work::Push {
        item: item_id(ITEM),
        sha: SHA.to_owned(),
        expect: None,
        onto: "worktree-gh-15".to_owned(),
    }
}

pub(super) fn pushed(outcome: PushOutcome) -> WorkResult {
    super::result(
        START,
        WorkOutcome::Pushed {
            item: item_id(ITEM),
            outcome,
        },
    )
}

pub(super) fn landed() -> PushOutcome {
    PushOutcome::Pushed {
        branch: BRANCH.to_owned(),
        head: HEAD.to_owned(),
        committed_on: None,
        template: None,
    }
}

pub(super) fn opened(
    opened: Result<PrOpening, String>,
    reviewers: Option<(Vec<String>, Result<WriteOutcome, String>)>,
    moved: Option<(String, HoldOutcome)>,
) -> WorkResult {
    super::result(
        START,
        WorkOutcome::PrOpened {
            item: item_id(ITEM),
            branch: BRANCH.to_owned(),
            opened,
            reviewers,
            ai: None,
            moved,
            assigned: None,
            project: None,
        },
    )
}

pub(super) fn created() -> PrOpening {
    PrOpening::Created {
        number: 40,
        url: PR_URL.to_owned(),
    }
}

pub(super) fn item_of(state: &HudState) -> &Item {
    &state.items[&item_id(ITEM)]
}

/// The one [`Work::OpenPr`] of `patch`, as its fields.
pub(super) fn open_of(patch: &Patch) -> (&Option<IssueKey>, &str, &Option<String>, &str, &str) {
    match patch.work.as_slice() {
        [
            Work::OpenPr {
                key,
                branch,
                base,
                title,
                body,
                ..
            },
        ] => (key, branch, base, title, body),
        other => panic!("one open: {other:?}"),
    }
}

/// acme-demo-15 after its `READY:` in a repository with no Check: it pushes.
fn pushing() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = running();
    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();
    (patch.state.unwrap(), inbox)
}

/// acme-demo-15 after its push landed: it opens its PR.
fn opening() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = pushing();
    let patch = apply_at(&state, &inbox, &pushed(landed())).unwrap();
    (patch.state.unwrap(), inbox)
}

/// The `Work::Push` of `patch`'s `READY:` result, as its branch.
fn pushed_onto(patch: &Patch) -> Option<&str> {
    patch.work.iter().find_map(|work| match work {
        Work::Push { onto, .. } => Some(onto.as_str()),
        _ => None,
    })
}

/// Issue #89: with a branch name pattern in the Setup, the first start names the Item's own
/// branch from it (Feature: `feat`, the issue's number, its title's slug), and the publish
/// pushes onto that branch; a pattern set after the start changes nothing.
#[test]
fn a_branch_pattern_names_the_branch_at_the_first_start_and_the_push_takes_it() {
    let (state, inbox) = past_gate();
    let state = with_rows(&state, json!({"branchPattern": "{type}/{issue}-{slug}"}));
    let started = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        item_of(&started).branch.as_deref(),
        Some("feat/15-issue-15")
    );
    assert_eq!(
        crate::domain::publish::own_branch(item_of(&started)).as_deref(),
        Some("feat/15-issue-15")
    );
    let started = with_rows(&started, json!({"branchPattern": "other/{issue}"}));
    let running = apply_at(&started, &inbox, &started_result())
        .unwrap()
        .state
        .unwrap();

    let patch = apply_at(&running, &inbox, &ready(SHA)).unwrap();

    assert_eq!(pushed_onto(&patch), Some("feat/15-issue-15"));
}

/// Issue #89: without a pattern the Item keeps no name and pushes onto `worktree-<name>`.
#[test]
fn without_a_branch_pattern_the_push_takes_the_worktree_branch() {
    let (state, inbox) = running();
    assert_eq!(item_of(&state).branch, None);

    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();

    assert_eq!(pushed_onto(&patch), Some("worktree-gh-15"));
}

/// Issue #89: a push whose Worker committed on a branch of its own says which, after the
/// pushed line; the PR opens from the branch pushed onto.
#[test]
fn a_worker_that_made_its_own_branch_is_named_in_the_history() {
    let (state, inbox) = pushing();

    let patch = apply_at(
        &state,
        &inbox,
        &pushed(PushOutcome::Pushed {
            branch: "worktree-gh-15".to_owned(),
            head: HEAD.to_owned(),
            committed_on: Some(BRANCH.to_owned()),
            template: None,
        }),
    )
    .unwrap();

    let next = patch.state.as_ref().unwrap();
    let lines: Vec<&str> = item_of(next).lines_since(None).collect();
    assert!(
        lines.contains(&"the Worker committed on gh-15-sort: its commit went onto worktree-gh-15"),
        "{lines:?}"
    );
    assert_eq!(open_of(&patch).1, "worktree-gh-15");
}

fn started_result() -> WorkResult {
    super::started(ITEM, false)
}

#[test]
fn checks_pass_then_push_then_open() {
    let (state, inbox) = running();
    let checked = with_rows(&state, json!({"checks": ["npm test"]}));
    let checking = apply_at(&checked, &inbox, &ready(SHA))
        .unwrap()
        .state
        .unwrap();

    let passed = apply_at(
        &checking,
        &inbox,
        &super::result(
            START,
            WorkOutcome::ChecksRan {
                item: item_id(ITEM),
                sha: SHA.to_owned(),
                result: ChecksResult::Passed,
                ignored: None,
                changed: None,
            },
        ),
    )
    .unwrap();

    assert_eq!(passed.work, vec![push()]);
    let at_push = passed.state.unwrap();
    assert_eq!(item_of(&at_push).step, Some(FlowStep::Publish));
    assert_eq!(item_of(&at_push).next.as_deref(), Some(PUSHES));
    assert_eq!(worker_of(&at_push, ITEM).state, WorkerState::Blocked);

    let open = apply_at(&at_push, &inbox, &pushed(landed())).unwrap();

    let (key, branch, base, title, body) = open_of(&open);
    assert_eq!(key.as_ref(), Some(&issue_key("acme/demo", 15)));
    assert_eq!(branch, BRANCH);
    assert_eq!(*base, None, "the default branch");
    assert_eq!(title, "Sort the list");
    assert_eq!(body, "It sorts by name.\n\nCloses #15");
    let at_open = open.state.unwrap();
    assert_eq!(
        lines_of(&at_open, ITEM, "pushed gh-15-sort at 3f9a2c1d4e5f"),
        1
    );
    assert_eq!(
        item_of(&at_open).next.as_deref(),
        Some("opens a PR for gh-15-sort")
    );

    let done = apply_at(&at_open, &inbox, &opened(Ok(created()), None, None)).unwrap();

    assert_eq!(
        done.work,
        vec![Work::read_pr(
            &item_id(ITEM),
            RepoName::new("acme/demo").unwrap(),
            40
        )]
    );
    let next = done.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.class, Class::InReview);
    assert_eq!(item.pr.as_ref().map(|pr| pr.number), Some(40));
    assert_eq!(item.step, Some(FlowStep::Publish), "until the PR is read");
    assert_eq!(item.next.as_deref(), Some(""));
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Done);
    assert_eq!(
        lines_of(&next, ITEM, &format!("PR #40 opened: {PR_URL}")),
        1
    );
}

/// A served Item at its QA, its `qa` plan asked at [`SHA`] and passed by the user's answer,
/// which went to the Worker (`sent to gh-15`).
pub(super) fn qa_passed() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = running();
    let mut state = with_rows(&state, crate::domain::examples::dev_rows(4111));
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.worker.as_mut().unwrap().port = Some(4111);
    item.add_line(&now(), crate::domain::checks::qa_serve_line(SHA));
    item.add_line(&now(), format!("QA: {URL} @ {SHA}"));
    item.add_line(&now(), crate::domain::checks::passed_line(SHA));
    let question: Question = serde_json::from_value(json!({
        "kind": "qa", "item": ITEM, "question": "Test the sort: 1 test", "recommended": null,
        "evidence": "the list", "options": [], "draft": null,
        "env": {"url": URL, "sha": SHA, "login": "admin"}, "round": 1,
        "tests": [{"id": "QA1", "criterion": "A1", "role": "user", "title": "Sorts by name",
            "steps": ["Open the list."], "expected": "Sorted by name.", "result": null}],
        "askedAt": NOW
    }))
    .unwrap();
    state.questions.insert(qid("acme-demo-15-qa-1"), question);
    let answer: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": "acme-demo-15-qa-1", "questionAskedAt": NOW,
        "answer": "QA1 PASS", "attachments": [], "at": NOW, "doneAt": NOW,
        "note": "sent to gh-15"
    }))
    .unwrap();
    inbox.insert(id("qa-answer"), answer);
    (state, inbox)
}

/// The QA pass leads to the publish: the Worker's `READY:` at the commit its QA ran on runs no
/// second check or serve, and the PR body holds the QA results.
#[test]
fn qa_pass_then_publish() {
    let (state, inbox) = qa_passed();

    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();

    assert_eq!(patch.work, vec![push(), turn_end_stop()]);
    let open = apply_at(&patch.state.unwrap(), &inbox, &pushed(landed())).unwrap();
    let (_, _, _, _, body) = open_of(&open);
    assert_eq!(
        body,
        "It sorts by name.\n\nCloses #15\n\n## Manual QA\n\n- QA1 Sorts by name: PASS"
    );
}

/// The head had an open PR already (a create the engine died after): that PR is taken, its
/// line the one an open writes, so it is the Run's own.
#[test]
fn an_existing_pr_for_the_head_is_taken_not_made_again() {
    let (state, inbox) = opening();

    let found = Ok(PrOpening::Found {
        number: 40,
        url: PR_URL.to_owned(),
    });
    let next = apply_at(&state, &inbox, &opened(found, None, None))
        .unwrap()
        .state
        .unwrap();

    assert_eq!(item_of(&next).pr.as_ref().map(|pr| pr.number), Some(40));
    assert_eq!(
        lines_of(&next, ITEM, &format!("PR #40 opened: {PR_URL}")),
        1
    );
    assert!(crate::domain::follow::is_own(item_of(&next), None));
}

/// A reconcile while the open was in flight pushes again (the same commit: harmless), and the
/// open after it lands once; the stale open of before the restart changes nothing.
#[test]
fn a_restart_after_the_push_opens_the_pr_once() {
    let (state, inbox) = opening();
    let rows = crate::domain::agents::parse_rows(
        &json!([{"id": "fake-acme-demo-15", "sessionId": "session-acme-demo-15",
            "name": "gh-15", "cwd": "/code/demo", "kind": "background", "startedAt": 2_000,
            "status": "idle", "state": "done"}])
        .to_string(),
    )
    .unwrap()
    .rows;
    let reconcile = super::result(
        START,
        WorkOutcome::Reconciled {
            host: local(),
            rows,
            clones: BTreeMap::from([(
                RepoName::new("acme/demo").unwrap(),
                PathBuf::from("/code/demo"),
            )]),
            again: true,
        },
    );

    let patch = apply_at(&state, &inbox, &reconcile).unwrap();

    assert!(patch.work.contains(&push()), "{:?}", patch.work);
    let again = patch.state.unwrap();
    assert_eq!(item_of(&again).next.as_deref(), Some(PUSHES));
    assert_eq!(
        apply_at(&again, &inbox, &opened(Ok(created()), None, None)),
        None,
        "an open from before the restart is stale"
    );
    let open = apply_at(&again, &inbox, &pushed(landed())).unwrap();
    assert_eq!(open_of(&open).1, BRANCH);
    let found = Ok(PrOpening::Found {
        number: 40,
        url: PR_URL.to_owned(),
    });
    let next = apply_at(&open.state.unwrap(), &inbox, &opened(found, None, None))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        lines_of(&next, ITEM, &format!("PR #40 opened: {PR_URL}")),
        1
    );
    assert_eq!(item_of(&next).class, Class::InReview);
}

/// Git's refusal blocks the Item with git's reason, no fix round and no escalation; `retry`
/// pushes again.
#[test]
fn a_refused_push_blocks_with_gits_reason() {
    let (state, inbox) = pushing();

    let blocked = apply_at(
        &state,
        &inbox,
        &pushed(PushOutcome::Refused {
            branch: BRANCH.to_owned(),
            reason: "fatal: Authentication failed".to_owned(),
        }),
    )
    .unwrap();

    assert_eq!(blocked.work, Vec::new());
    let next = blocked.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some("push refused: fatal: Authentication failed")
    );
    assert_eq!(
        lines_of(&next, ITEM, "push refused: fatal: Authentication failed"),
        1
    );
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Failed);

    let (doc_id, retry) = command("retry", Some(ITEM));
    let again = taken_patch(&next, &inbox, &doc_id, &retry);

    assert_eq!(again.work, vec![push()]);
    let pushing_again = again.state.unwrap();
    assert_eq!(item_of(&pushing_again).next.as_deref(), Some(PUSHES));
    assert_eq!(item_of(&pushing_again).class, Class::Todo);
    assert_eq!(lines_of(&pushing_again, ITEM, PUBLISH_AGAIN), 1);
    assert_eq!(worker_of(&pushing_again, ITEM).state, WorkerState::Blocked);
}

/// The reviewers asked are written as a line, and a refusal says why without losing the PR.
#[test]
fn reviewers_from_the_setup_minus_me() {
    let (state, inbox) = opening();
    let logins = vec!["reviewer-a".to_owned(), "reviewer-b".to_owned()];

    let asked = apply_at(
        &state,
        &inbox,
        &opened(
            Ok(created()),
            Some((logins.clone(), Ok(WriteOutcome::Sent))),
            None,
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let refused = apply_at(
        &state,
        &inbox,
        &opened(
            Ok(created()),
            Some((logins, Err("no such user".to_owned()))),
            None,
        ),
    )
    .unwrap()
    .state
    .unwrap();

    assert_eq!(
        lines_of(&asked, ITEM, "requested @reviewer-a, @reviewer-b"),
        1
    );
    assert_eq!(
        lines_of(
            &refused,
            ITEM,
            "could not request @reviewer-a, @reviewer-b: no such user"
        ),
        1
    );
    assert_eq!(item_of(&refused).class, Class::InReview);
}

#[test]
fn the_card_moves_to_the_review_word() {
    let (state, inbox) = opening();

    let next = apply_at(
        &state,
        &inbox,
        &opened(
            Ok(created()),
            None,
            Some(("In Review".to_owned(), HoldOutcome::Moved)),
        ),
    )
    .unwrap()
    .state
    .unwrap();

    assert_eq!(lines_of(&next, ITEM, "moved to In Review"), 1);
}

/// `pushing()` with acme-demo-15's issue holding open sub-issues and a task (issue #42), on a
/// Setup whose board names its words when `board`.
fn pushing_an_epic(board: bool) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = pushing();
    let mut state = if board {
        with_rows(&state, crate::domain::examples::agents_rows())
    } else {
        state
    };
    state.items.get_mut(&item_id(ITEM)).unwrap().unfinished =
        Some(crate::domain::epic::Unfinished {
            open_sub_issues: 2,
            sub_issues: 5,
            open_tasks: 1,
            open_blockers: 0,
        });
    (state, inbox)
}

/// Issue #42: an issue with unfinished work opens a PR that is only `Part of` it, and its
/// card stays where the claim put it, with a line that says why; without Board words only
/// the body changes.
#[test]
fn an_epics_pr_is_part_of_it_and_its_card_stays() {
    let stays = "stays at In Progress: 2 of 5 sub-issues and 1 task open";
    for board in [true, false] {
        let (state, inbox) = pushing_an_epic(board);

        let open = apply_at(&state, &inbox, &pushed(landed())).unwrap();

        let (key, _, _, _, body) = open_of(&open);
        assert_eq!(*key, None, "no card moves to the review word");
        assert_eq!(body, "It sorts by name.\n\nPart of #15");
        let next = apply_at(
            &open.state.unwrap(),
            &inbox,
            &opened(Ok(created()), None, None),
        )
        .unwrap()
        .state
        .unwrap();
        assert_eq!(
            lines_of(&next, ITEM, stays),
            usize::from(board),
            "board: {board}"
        );
        assert_eq!(item_of(&next).class, Class::InReview);
    }
}

/// Under the write guard the push reads the branch and sends nothing, and the open's writes
/// are held: one "would" line each, and the Item says the guard holds it.
#[test]
fn under_the_guard_every_write_is_a_would_line() {
    let (state, inbox) = pushing();
    let guarded = |state: &HudState, result: &WorkResult| {
        in_context_guarded(&now(), &[], true, |ctx| apply(state, &inbox, result, ctx)).unwrap()
    };

    let open = guarded(
        &state,
        &pushed(PushOutcome::Guarded {
            branch: BRANCH.to_owned(),
        }),
    );
    assert_eq!(open_of(&open).1, BRANCH);
    let held = guarded(
        &open.state.unwrap(),
        &opened(
            Ok(PrOpening::Guarded),
            Some((vec!["reviewer-a".to_owned()], Ok(WriteOutcome::Guarded))),
            Some(("In Review".to_owned(), HoldOutcome::Guarded)),
        ),
    );

    assert_eq!(held.work, Vec::new());
    let next = held.state.unwrap();
    for line in [
        "would push gh-15-sort",
        "would open a PR for gh-15-sort",
        "would request @reviewer-a",
        "would move to In Review",
    ] {
        assert_eq!(lines_of(&next, ITEM, line), 1, "{line}");
    }
    assert_eq!(item_of(&next).next.as_deref(), Some(PUBLISH_HELD));
    assert_eq!(item_of(&next).pr, None);
}

/// The cherry-pick Worker's `READY:` takes the same path: no QA, onto its base branch, closing
/// nothing and moving no card; its PR is followed as the Item's `cherry-pick`.
#[test]
fn a_cherry_pick_ready_opens_onto_its_base() {
    let (state, inbox) = running();
    let mut state = with_rows(&state, crate::domain::examples::dev_rows(4111));
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.cherry_pick_of = Some(31);
    item.rating.as_mut().unwrap().cherry_pick = "release/12".to_owned();
    item.worker.as_mut().unwrap().port = Some(4111);

    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();

    assert_eq!(
        patch.work,
        vec![
            Work::Push {
                item: item_id(ITEM),
                sha: SHA.to_owned(),
                expect: None,
                onto: "worktree-gh-15-cherry-pick".to_owned(),
            },
            turn_end_stop()
        ],
        "no qa-serve for a cherry-pick; onto the cherry-pick Worker's own branch"
    );
    let open = apply_at(&patch.state.unwrap(), &inbox, &pushed(landed())).unwrap();
    let (key, _, base, _, body) = open_of(&open);
    assert_eq!(*key, None);
    assert_eq!(base.as_deref(), Some("release/12"));
    assert_eq!(body, "It sorts by name.");
    let next = apply_at(
        &open.state.unwrap(),
        &inbox,
        &opened(Ok(created()), None, None),
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(item_of(&next).class, Class::CherryPick);
}

/// A late push for an Item that no longer pushes changes nothing.
#[test]
fn a_late_push_changes_nothing() {
    let (state, inbox) = opening();

    assert_eq!(apply_at(&state, &inbox, &pushed(landed())), None);
}

/// GitHub's refusal of the open (after its waits) blocks the Item with GitHub's words.
#[test]
fn a_github_failure_blocks_with_its_reason() {
    let (state, inbox) = opening();

    let next = apply_at(
        &state,
        &inbox,
        &opened(
            Err("Resource not accessible by integration".to_owned()),
            None,
            None,
        ),
    )
    .unwrap()
    .state
    .unwrap();

    assert_eq!(
        item_of(&next).next.as_deref(),
        Some("PR not opened: Resource not accessible by integration")
    );
    assert_eq!(item_of(&next).class, Class::Blocked);
}

/// Ruling R33: the rating's Copilot rides on the open (the worker prompt promised it), and a
/// refused bot ask is a line, never a block.
#[test]
fn the_ai_reviewer_is_asked_and_a_refusal_is_a_line() {
    let (mut state, inbox) = pushing();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.rating.as_mut().unwrap().copilot = true;

    let open = apply_at(&state, &inbox, &pushed(landed())).unwrap();

    assert!(
        matches!(
            open.work.as_slice(),
            [Work::OpenPr {
                ai: Some(crate::domain::ai_reviewer::AiReviewer::Copilot),
                ..
            }]
        ),
        "{:?}",
        open.work
    );
    let refused = super::result(
        START,
        WorkOutcome::PrOpened {
            item: item_id(ITEM),
            branch: BRANCH.to_owned(),
            opened: Ok(created()),
            reviewers: Some((vec!["reviewer-a".to_owned()], Ok(WriteOutcome::Sent))),
            ai: Some((
                crate::domain::ai_reviewer::AiReviewer::Copilot,
                Err("Could not resolve to a Bot".to_owned()),
            )),
            moved: None,
            assigned: None,
            project: None,
        },
    );
    let next = apply_at(&open.state.unwrap(), &inbox, &refused)
        .unwrap()
        .state
        .unwrap();

    assert_eq!(
        lines_of(&next, ITEM, "Copilot not asked: Could not resolve to a Bot"),
        1
    );
    assert_eq!(lines_of(&next, ITEM, "requested @reviewer-a"), 1);
    assert_eq!(item_of(&next).class, Class::InReview);
}

// P2 Task 9: the remote branch. A stale one asks; a merged one goes.

/// The Item's own engine-made branch (`worktree-<Worker name>`, Ruling R40).
const OWN: &str = "worktree-gh-15";
/// The old branch's head on GitHub: a commit of an earlier try.
const OLD: &str = "c98d7a08b661f3e4d5c6b7a8091a2b3c4d5e6f70";
/// The branch's head after someone pushed to it again.
const MOVED: &str = "d43624b0a1b2c3d4e5f60718293a4b5c6d7e8f90";

fn read_branch() -> Work {
    Work::ReadBranch {
        item: item_id(ITEM),
        repo: RepoName::new("acme/demo").unwrap(),
        branch: OWN.to_owned(),
    }
}

fn refused(reason: &str) -> WorkResult {
    pushed(PushOutcome::Refused {
        branch: OWN.to_owned(),
        reason: reason.to_owned(),
    })
}

fn branch_read(read: Result<Option<RemoteBranch>, String>) -> WorkResult {
    super::result(
        START,
        WorkOutcome::BranchRead {
            item: item_id(ITEM),
            branch: OWN.to_owned(),
            read,
        },
    )
}

fn remote(oid: &str, open_pr: Option<u32>) -> RemoteBranch {
    RemoteBranch {
        oid: oid.to_owned(),
        committed_at: Some("2026-11-10T09:00:00Z".to_owned()),
        open_pr,
        default: false,
    }
}

/// acme-demo-15 asked whether to replace its old branch at [`OLD`]: the card
/// `branch-acme-demo-15-1`.
fn asking() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = pushing();
    let reading = apply_at(&state, &inbox, &refused("[rejected] (non-fast-forward)"))
        .unwrap()
        .state
        .unwrap();
    let asked = apply_at(&reading, &inbox, &branch_read(Ok(Some(remote(OLD, None)))))
        .unwrap()
        .state
        .unwrap();
    (asked, inbox)
}

/// The patch of `answer` on the card `card` of `state`, and the inbox with the answer taken.
fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    card: &str,
    answer: &str,
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (doc_id, doc) = answer_to(state, &qid(card), answer);
    let patch = taken_patch(state, inbox, &doc_id, &doc);
    let mut inbox = inbox.clone();
    inbox.extend(patch.inbox.clone());
    (patch, inbox)
}

#[test]
fn a_stale_branch_with_no_pr_asks_to_replace() {
    let (state, inbox) = pushing();

    let reading = apply_at(&state, &inbox, &refused("[rejected] (non-fast-forward)")).unwrap();

    assert_eq!(reading.work, vec![read_branch()]);
    let reading = reading.state.unwrap();
    assert_eq!(item_of(&reading).next.as_deref(), Some(PUSHES));
    assert_eq!(item_of(&reading).class, Class::Todo, "not blocked");
    let asked = apply_at(&reading, &inbox, &branch_read(Ok(Some(remote(OLD, None))))).unwrap();

    assert_eq!(asked.asked, vec![qid("branch-acme-demo-15-1")]);
    assert_eq!(asked.work, Vec::new());
    let next = asked.state.unwrap();
    let card = &next.questions[&qid("branch-acme-demo-15-1")];
    assert_eq!(
        card.text(),
        "The branch worktree-gh-15 is on GitHub from an earlier try, with no open PR. Replace it?"
    );
    let Question::Confirm {
        evidence, options, ..
    } = card
    else {
        panic!("{card:?}");
    };
    assert_eq!(
        evidence,
        "worktree-gh-15 at c98d7a08b661, last commit 2026-11-10"
    );
    assert_eq!(options, &["Yes".to_owned(), "No".to_owned()]);
    assert_eq!(item_of(&next).next.as_deref(), Some(WAITS_FOR_ANSWER));
    assert_eq!(item_of(&next).step, Some(FlowStep::Publish));
}

#[test]
fn yes_pushes_with_a_lease_on_the_old_sha() {
    let (state, inbox) = asking();

    let (yes, inbox) = answered(&state, &inbox, "branch-acme-demo-15-1", "Yes");

    // The branch is read again: the lease takes its full oid, which the clone may lack.
    assert_eq!(yes.work, vec![read_branch()]);
    let reading = yes.state.unwrap();
    assert_eq!(item_of(&reading).next.as_deref(), Some(PUSHES));
    let lease = apply_at(&reading, &inbox, &branch_read(Ok(Some(remote(OLD, None))))).unwrap();
    assert_eq!(
        lease.work,
        vec![Work::Push {
            item: item_id(ITEM),
            sha: SHA.to_owned(),
            expect: Some(OLD.to_owned()),
            onto: OWN.to_owned(),
        }]
    );
    assert_eq!(lease.asked, Vec::<QuestionId>::new());
    let leasing = lease.state.unwrap();

    // Someone pushed to the branch in between: the lease refuses, and the card asks again.
    let moved = apply_at(&leasing, &inbox, &refused("[rejected] (stale info)")).unwrap();
    assert_eq!(moved.work, vec![read_branch()]);
    let again = apply_at(
        &moved.state.unwrap(),
        &inbox,
        &branch_read(Ok(Some(remote(MOVED, None)))),
    )
    .unwrap();
    assert_eq!(again.asked, vec![qid("branch-acme-demo-15-2")]);
    let Question::Confirm { evidence, .. } =
        &again.state.unwrap().questions[&qid("branch-acme-demo-15-2")]
    else {
        panic!("a confirm");
    };
    assert!(
        evidence.starts_with("worktree-gh-15 at d43624b0a1b2"),
        "{evidence}"
    );
}

/// A Yes on an old head the branch no longer has asks again on the new one.
#[test]
fn yes_on_a_moved_branch_asks_again() {
    let (state, inbox) = asking();
    let (yes, inbox) = answered(&state, &inbox, "branch-acme-demo-15-1", "Yes");

    let again = apply_at(
        &yes.state.unwrap(),
        &inbox,
        &branch_read(Ok(Some(remote(MOVED, None)))),
    )
    .unwrap();

    assert_eq!(again.asked, vec![qid("branch-acme-demo-15-2")]);
    assert_eq!(again.work, Vec::new());
}

#[test]
fn no_blocks_with_the_reason() {
    let (state, inbox) = asking();

    let (no, inbox) = answered(&state, &inbox, "branch-acme-demo-15-1", "No");

    assert_eq!(no.work, Vec::new());
    let blocked = no.state.unwrap();
    let item = item_of(&blocked);
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some("push refused: an old branch worktree-gh-15 is on GitHub")
    );
    let (doc_id, retry) = command("retry", Some(ITEM));
    assert_eq!(
        taken_patch(&blocked, &inbox, &doc_id, &retry).work,
        vec![push()],
        "RETRY publishes again"
    );
}

/// Ruling R38: an open PR of the old branch is no PR the engine opened: the Item blocks, and
/// writes no "PR #<n> opened:" line (so no later merge deletes that branch).
#[test]
fn a_branch_with_an_open_pr_blocks() {
    let (state, inbox) = pushing();
    let reading = apply_at(&state, &inbox, &refused("[rejected] (non-fast-forward)"))
        .unwrap()
        .state
        .unwrap();

    let blocked = apply_at(
        &reading,
        &inbox,
        &branch_read(Ok(Some(remote(OLD, Some(40))))),
    )
    .unwrap();

    assert_eq!(blocked.asked, Vec::<QuestionId>::new(), "no card");
    assert_eq!(blocked.work, Vec::new(), "no PR taken");
    let next = blocked.state.unwrap();
    assert_eq!(item_of(&next).class, Class::Blocked);
    assert_eq!(
        item_of(&next).next.as_deref(),
        Some("push refused: the branch worktree-gh-15 has an open PR #40")
    );
    assert_eq!(item_of(&next).pr, None);
    assert!(!crate::domain::follow::is_own(item_of(&next), None));
    let (doc_id, retry) = command("retry", Some(ITEM));
    assert_eq!(
        taken_patch(&next, &inbox, &doc_id, &retry).work,
        vec![push()],
        "RETRY publishes again"
    );
}

/// Ruling R40: a refused branch that is not the Item's own engine-made one (the default branch,
/// a branch the agent named, another person's) blocks at once with git's reason: no read, no
/// card.
#[test]
fn a_branch_not_the_items_own_blocks_at_once() {
    for branch in ["main", "gh-15-sort", "worktree-gh-16"] {
        let (state, inbox) = pushing();

        let blocked = apply_at(
            &state,
            &inbox,
            &pushed(PushOutcome::Refused {
                branch: branch.to_owned(),
                reason: "[rejected] (non-fast-forward)".to_owned(),
            }),
        )
        .unwrap();

        assert_eq!(blocked.work, Vec::new(), "{branch}");
        let next = blocked.state.unwrap();
        assert_eq!(item_of(&next).class, Class::Blocked, "{branch}");
        assert_eq!(
            item_of(&next).next.as_deref(),
            Some("push refused: [rejected] (non-fast-forward)"),
            "{branch}"
        );
    }
}

/// Ruling R40: the Item's own branch that GitHub reads as the repository's default branch is
/// never replaced: blocked with git's reason, no card.
#[test]
fn the_default_branch_is_never_asked() {
    let (state, inbox) = pushing();
    let reading = apply_at(&state, &inbox, &refused("[rejected] (fetch first)"))
        .unwrap()
        .state
        .unwrap();
    let default = RemoteBranch {
        default: true,
        ..remote(OLD, None)
    };

    let blocked = apply_at(&reading, &inbox, &branch_read(Ok(Some(default)))).unwrap();

    assert_eq!(blocked.asked, Vec::<QuestionId>::new());
    assert_eq!(
        item_of(&blocked.state.unwrap()).next.as_deref(),
        Some("push refused: [rejected] (fetch first)")
    );
}

/// A branch read that fails blocks with why; `retry` publishes again.
#[test]
fn a_branch_read_that_fails_blocks() {
    let (state, inbox) = pushing();
    let reading = apply_at(&state, &inbox, &refused("[rejected] (fetch first)"))
        .unwrap()
        .state
        .unwrap();

    let blocked = apply_at(
        &reading,
        &inbox,
        &branch_read(Err("Bad credentials".to_owned())),
    )
    .unwrap()
    .state
    .unwrap();

    assert_eq!(item_of(&blocked).class, Class::Blocked);
    assert_eq!(
        item_of(&blocked).next.as_deref(),
        Some("push refused: the branch worktree-gh-15 did not read: Bad credentials")
    );
}

/// A fix round's push onto its PR's branch is no first push: a refusal there reads no branch. Since
/// issue #128 a refusal for the PR branch's new commits fetches that branch (`pr_branch`), and any
/// other refusal blocks as before.
#[test]
fn a_refusal_with_a_pr_reads_no_branch() {
    let (mut state, inbox) = pushing();
    state.items.get_mut(&item_id(ITEM)).unwrap().pr = Some(crate::domain::item::Pr::opened(40));

    let moved = apply_at(&state, &inbox, &refused("[rejected] (non-fast-forward)")).unwrap();
    let blocked = apply_at(
        &state,
        &inbox,
        &refused("[remote rejected] (protected branch hook declined)"),
    )
    .unwrap();

    assert!(
        matches!(moved.work.as_slice(), [Work::FetchBase { .. }]),
        "{:?}",
        moved.work
    );
    assert_eq!(blocked.work, Vec::new());
    assert_eq!(item_of(&blocked.state.unwrap()).class, Class::Blocked);
}

/// acme-demo-15 with its own PR #40 open on its own branch [`OWN`], read once.
fn on_its_pr() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = opening();
    let mut next = apply_at(&state, &inbox, &opened(Ok(created()), None, None))
        .unwrap()
        .state
        .unwrap();
    let pr = next
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .pr
        .as_mut()
        .unwrap();
    pr.head_ref = Some(OWN.to_owned());
    pr.head = Some(HEAD.to_owned());
    pr.head_repo = Some(RepoName::new("acme/demo").unwrap());
    (next, inbox)
}

fn merged_40() -> WorkResult {
    super::result(
        START,
        WorkOutcome::PrRead {
            item: item_id(ITEM),
            number: 40,
            read: Ok(crate::domain::pr_facts::PrRead::Merged {
                merged_at: None,
                closes: vec![issue_key("acme/demo", 15)],
            }),
        },
    )
}

fn delete_branch() -> Work {
    Work::DeleteBranch {
        item: item_id(ITEM),
        repo: RepoName::new("acme/demo").unwrap(),
        branch: OWN.to_owned(),
        head: HEAD.to_owned(),
    }
}

fn deleted(outcome: Result<BranchDeletion, String>) -> WorkResult {
    super::result(
        START,
        WorkOutcome::BranchDeleted {
            item: item_id(ITEM),
            branch: OWN.to_owned(),
            outcome,
        },
    )
}

#[test]
fn after_the_merge_the_head_branch_is_deleted() {
    let (state, inbox) = on_its_pr();

    let merged = apply_at(&state, &inbox, &merged_40()).unwrap();

    assert!(merged.work.contains(&delete_branch()), "{:?}", merged.work);
    let done = merged.state.unwrap();
    assert_eq!(item_of(&done).class, Class::Done);
    let landed = apply_at(&done, &inbox, &deleted(Ok(BranchDeletion::Deleted)))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        lines_of(&landed, ITEM, "deleted the branch worktree-gh-15"),
        1
    );
    // A refusal is a line, never a block.
    let refused = apply_at(
        &done,
        &inbox,
        &deleted(Err("Reference does not exist".to_owned())),
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(
        lines_of(
            &refused,
            ITEM,
            "could not delete the branch worktree-gh-15: Reference does not exist"
        ),
        1
    );
    assert_eq!(item_of(&refused).class, Class::Done);
    // Once it landed, a second read of the merge sends no second delete.
    let again = apply_at(&landed, &inbox, &merged_40());
    assert!(
        again.is_none_or(|patch| !patch.work.contains(&delete_branch())),
        "deleted once"
    );
}

/// The repository's own "Automatically delete head branches" deletes it: a line, no write.
#[test]
fn the_repositorys_own_delete_on_merge_skips_it() {
    let (state, inbox) = on_its_pr();
    let done = apply_at(&state, &inbox, &merged_40())
        .unwrap()
        .state
        .unwrap();

    let skipped = apply_at(&done, &inbox, &deleted(Ok(BranchDeletion::DeletesOnMerge)))
        .unwrap()
        .state
        .unwrap();

    assert_eq!(
        lines_of(
            &skipped,
            ITEM,
            "the repository deletes the branch worktree-gh-15 on merge"
        ),
        1
    );
}

/// Ruling R39 and the merged head: a branch an open PR is based on, or one that moved after the
/// merge, is kept with why; that line lands, so no delete is sent again.
#[test]
fn a_branch_in_use_after_the_merge_is_kept() {
    let (state, inbox) = on_its_pr();
    let done = apply_at(&state, &inbox, &merged_40())
        .unwrap()
        .state
        .unwrap();

    for (outcome, line) in [
        (
            BranchDeletion::BasedOn { pr: 41 },
            "kept the branch worktree-gh-15: PR #41 is based on it",
        ),
        (
            BranchDeletion::Moved,
            "kept the branch worktree-gh-15: it moved after the merge",
        ),
    ] {
        let kept = apply_at(&done, &inbox, &deleted(Ok(outcome)))
            .unwrap()
            .state
            .unwrap();

        assert_eq!(lines_of(&kept, ITEM, line), 1);
        assert!(
            apply_at(&kept, &inbox, &merged_40())
                .is_none_or(|patch| !patch.work.contains(&delete_branch())),
            "kept once: {line}"
        );
    }
}

#[test]
fn a_forks_head_is_not_deleted() {
    let (mut state, inbox) = on_its_pr();
    let pr = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .pr
        .as_mut()
        .unwrap();
    pr.fork = true;
    pr.head_repo = Some(RepoName::new("someone/demo").unwrap());

    let merged = apply_at(&state, &inbox, &merged_40()).unwrap();

    assert!(
        !merged
            .work
            .iter()
            .any(|work| matches!(work, Work::DeleteBranch { .. })),
        "{:?}",
        merged.work
    );
}

/// A PR the engine did not open (the user's, an earlier tool's) keeps its branch.
#[test]
fn a_pr_the_engine_did_not_open_keeps_its_branch() {
    let (mut state, inbox) = on_its_pr();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.history
        .retain(|_, line| !line.starts_with("PR #40 opened: "));

    let merged = apply_at(&state, &inbox, &merged_40());

    assert!(
        merged.is_none_or(|patch| !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::DeleteBranch { .. }))),
        "no delete"
    );
}

/// Ruling R44's resumed Item: the engine took (not made) the PR of a branch a person made, so
/// after the merge that branch stays, though the engine wrote the "PR #40 opened" line.
#[test]
fn a_taken_prs_branch_a_person_made_is_kept() {
    let (mut state, inbox) = on_its_pr();
    let pr = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .pr
        .as_mut()
        .unwrap();
    pr.head_ref = Some("feature/x".to_owned());

    let merged = apply_at(&state, &inbox, &merged_40());

    assert!(
        merged.is_none_or(|patch| !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::DeleteBranch { .. }))),
        "no delete"
    );
}

#[test]
fn under_the_guard_both_are_would_lines() {
    let guarded = |state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, result: &WorkResult| {
        in_context_guarded(&now(), &[], true, |ctx| apply(state, inbox, result, ctx)).unwrap()
    };
    // The replace: a Yes on a card asked before the guard was on.
    let (state, inbox) = asking();
    let (doc_id, yes) = answer_to(&state, &qid("branch-acme-demo-15-1"), "Yes");
    let replace = taken_guarded(&state, &inbox, &doc_id, &yes);
    assert_eq!(
        replace.work,
        vec![push()],
        "a plain push, which the guard holds"
    );
    let replacing = replace.state.unwrap();
    assert_eq!(
        lines_of(&replacing, ITEM, "would replace the branch worktree-gh-15"),
        1
    );

    // The delete after the merge.
    let (state, inbox) = on_its_pr();
    let merged = guarded(&state, &inbox, &merged_40());
    assert!(merged.work.contains(&delete_branch()), "{:?}", merged.work);
    let held = guarded(
        &merged.state.unwrap(),
        &inbox,
        &deleted(Ok(BranchDeletion::Guarded)),
    )
    .state
    .unwrap();
    assert_eq!(
        lines_of(&held, ITEM, "would delete the branch worktree-gh-15"),
        1
    );
}

/// Ruling R41: a first publish goes onto the Item's own branch `worktree-<Worker name>`, the
/// engine's record, whatever branch the agent's worktree is on (`main` included): the argv
/// names that branch only.
#[test]
fn the_first_push_goes_onto_the_items_own_branch() {
    let (state, inbox) = running();

    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();

    let [
        Work::Push { onto, expect, .. },
        Work::Stop { then: None, .. },
    ] = patch.work.as_slice()
    else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(onto, "worktree-gh-15");
    assert_eq!(*expect, None);
    let argv = crate::domain::publish::push_argv(
        (None, false),
        std::path::Path::new("/home/me/.local/share/jarvis-app/no-hooks"),
        (HEAD, onto),
        None,
    );
    assert_eq!(
        argv.last().map(String::as_str),
        Some("3f9a2c1d4e5f60718293a4b5c6d7e8f901234567:refs/heads/worktree-gh-15")
    );
    assert!(!argv.iter().any(|word| word.contains("main")), "{argv:?}");
}

/// A fix round's push goes onto its PR's head branch (the engine's record); while that is not
/// known it blocks, and never falls back to the branch the worktree's `HEAD` names.
#[test]
fn a_fix_round_pushes_onto_the_prs_head_branch() {
    let (mut state, _) = running();
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    let mut pr = crate::domain::item::Pr::opened(40);
    pr.head_ref = Some("gh-15-sort".to_owned());
    it.pr = Some(pr);
    let mut unknown = state.clone();
    unknown
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .pr
        .as_mut()
        .unwrap()
        .head_ref = None;

    let onto_head = crate::domain::rules::publish_begin(
        &item_id(ITEM),
        state.items.get_mut(&item_id(ITEM)).unwrap(),
        SHA,
        &now(),
    );
    let blocked = crate::domain::rules::publish_begin(
        &item_id(ITEM),
        unknown.items.get_mut(&item_id(ITEM)).unwrap(),
        SHA,
        &now(),
    );

    assert!(
        matches!(onto_head.as_slice(), [Work::Push { onto, .. }] if onto == "gh-15-sort"),
        "{onto_head:?}"
    );
    assert_eq!(blocked, Vec::new());
    assert_eq!(
        item_of(&unknown).next.as_deref(),
        Some("push did not run: PR #40's head branch is not known")
    );
}

/// Ruling R44: an Item that resumes its issue's linked PR (the rating's resume branch, kept
/// only when `origin` listed it) publishes onto that PR's branch, so the open step takes the
/// PR (`PullRequestOfHead`) and opens no second one; a cherry-pick's Worker goes onto its own.
#[test]
fn a_resumed_item_publishes_onto_its_prs_branch() {
    let (mut state, inbox) = running();
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    it.rating.as_mut().unwrap().resume_branch = "gh-15-draft".to_owned();

    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();

    let [Work::Push { onto, .. }, Work::Stop { then: None, .. }] = patch.work.as_slice() else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(onto, "gh-15-draft");
    let open = apply_at(
        &patch.state.unwrap(),
        &inbox,
        &pushed(PushOutcome::Pushed {
            branch: "gh-15-draft".to_owned(),
            head: HEAD.to_owned(),
            committed_on: None,
            template: None,
        }),
    )
    .unwrap();
    assert_eq!(
        open_of(&open).1,
        "gh-15-draft",
        "the open reads that head's PR"
    );

    let mut picking = state.clone();
    picking
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .cherry_pick_of = Some(31);
    let it = picking.items.get(&item_id(ITEM)).unwrap();
    assert_eq!(
        crate::domain::publish::publish_branch(it, &crate::domain::publish::publish_flow(it))
            .as_deref(),
        Some("worktree-gh-15-cherry-pick")
    );
}

/// Ruling R44: a linked PR from a fork's `main` gives the Item no resume branch, though `origin`
/// lists a `main` of its own: its first publish goes onto its own `worktree-<name>`. A draft
/// PR's branch in the issue's own repository is its resume branch and its publish's target.
#[test]
fn a_fork_pr_from_main_publishes_onto_the_items_own_branch() {
    use crate::domain::board::{IssueState, LinkedPr, PullRequestState};
    use crate::domain::rating::{RatingFacts, RatingPr, resume_branch_of};
    let linked = |branch: &str, in_repository: bool| RatingFacts {
        title: "Sort the list".to_owned(),
        body: String::new(),
        issue_type: None,
        state: IssueState::Open,
        comments: Vec::new(),
        parent: None,
        blocked_by: Vec::new(),
        linked_prs: vec![RatingPr {
            in_repository,
            ..RatingPr::from(LinkedPr {
                url: "https://github.com/acme/demo/pull/40".to_owned(),
                state: PullRequestState::Open,
                is_draft: true,
                head_ref_name: branch.to_owned(),
            })
        }],
        fields: BTreeMap::new(),
        default_branch: Some("main".to_owned()),
    };
    // The rating's resume branch as the engine decides it from the read (`origin` lists both).
    let onto = |facts: &RatingFacts| {
        let (mut state, inbox) = running();
        let it = state.items.get_mut(&item_id(ITEM)).unwrap();
        it.rating.as_mut().unwrap().resume_branch = resume_branch_of(facts).unwrap_or_default();
        let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();
        let [Work::Push { onto, .. }, Work::Stop { then: None, .. }] = patch.work.as_slice() else {
            panic!("{:?}", patch.work);
        };
        onto.clone()
    };

    assert_eq!(onto(&linked("main", false)), "worktree-gh-15");
    assert_eq!(onto(&linked("main", true)), "worktree-gh-15");
    assert_eq!(onto(&linked("gh-15-draft", true)), "gh-15-draft");
}

/// Ruling R45: the default branch is never a push's target. The rules send each push onto the
/// branch they record (here a fix round on a PR whose head is `main`); the push itself does not
/// run onto the repository's default branch (`work::publish::push` reads it from GitHub), and the
/// Item blocks with RETRY.
#[test]
fn a_push_onto_the_default_branch_blocks_with_retry() {
    let (mut state, inbox) = running();
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    let mut pr = crate::domain::item::Pr::opened(40);
    pr.head_ref = Some("main".to_owned());
    it.pr = Some(pr);
    let text = "FIXED: 3f9a2c1";
    let fixed = apply_at(&state, &inbox, &polled(ended_row(), text, None)).unwrap();
    assert!(
        matches!(fixed.work.as_slice(), [Work::Push { onto, .. }, Work::Stop { then: None, .. }] if onto == "main"),
        "{:?}",
        fixed.work
    );

    let blocked = apply_at(
        &fixed.state.unwrap(),
        &inbox,
        &pushed(PushOutcome::NotRun("main is the default branch".to_owned())),
    )
    .unwrap()
    .state
    .unwrap();

    assert_eq!(item_of(&blocked).class, Class::Blocked);
    assert_eq!(
        item_of(&blocked).next.as_deref(),
        Some("push did not run: main is the default branch")
    );
    let (doc_id, retry) = command("retry", Some(ITEM));
    assert!(
        matches!(taken_patch(&blocked, &inbox, &doc_id, &retry).work.as_slice(),
            [Work::Push { onto, .. }] if onto == "main"),
        "RETRY sends the push again, which the run refuses again"
    );
}

/// Ruling R45: a branch card's Yes replaces only the Item's own branch: a card naming another
/// branch (a store an older engine wrote, a hand edit) blocks at the answer and at the read.
#[test]
fn a_yes_for_a_branch_not_the_items_own_blocks() {
    let (mut state, inbox) = asking();
    let card = qid("branch-acme-demo-15-1");
    if let Some(Question::Confirm { evidence, .. }) = state.questions.get_mut(&card) {
        *evidence = "main at c98d7a08b661, last commit 2026-11-10".to_owned();
    }

    let (yes, inbox) = answered(&state, &inbox, "branch-acme-demo-15-1", "Yes");

    assert_eq!(yes.work, Vec::new());
    let blocked = yes.state.unwrap();
    assert_eq!(
        item_of(&blocked).next.as_deref(),
        Some("push did not run: main is not the Item's own branch")
    );
    // The read after a Yes the store already holds: the lease is not sent either.
    let mut reading = blocked.clone();
    reading.items.get_mut(&item_id(ITEM)).unwrap().next = Some(PUSHES.to_owned());
    let mut with_yes = inbox.clone();
    with_yes.insert(
        id("taken-yes"),
        taken_answer(card.as_str(), &state.questions[&card], "Yes"),
    );
    let read = apply_at(
        &reading,
        &with_yes,
        &super::result(
            START,
            WorkOutcome::BranchRead {
                item: item_id(ITEM),
                branch: "main".to_owned(),
                read: Ok(Some(remote(OLD, None))),
            },
        ),
    )
    .unwrap();
    assert_eq!(read.work, Vec::new());
    assert_eq!(
        item_of(&read.state.unwrap()).next.as_deref(),
        Some("push did not run: main is not the Item's own branch")
    );
}

/// Issue #32: a PR text with no `Title:` line opens with a conventional title of the Item's
/// flow (Feature: `feat:`) and its title, and a line says so.
#[test]
fn no_title_line_opens_with_a_conventional_title_and_a_line() {
    let (state, inbox) = running();
    let untitled = polled(
        ended_row(),
        &format!("It sorts by name.\nREADY: {SHA}"),
        None,
    );
    let at_push = apply_at(&state, &inbox, &untitled).unwrap().state.unwrap();

    let open = apply_at(&at_push, &inbox, &pushed(landed())).unwrap();

    let (_, _, _, title, body) = open_of(&open);
    assert_eq!(
        (title, body),
        ("feat: Issue 15", "It sorts by name.\n\nCloses #15")
    );
    assert_eq!(
        lines_of(
            &open.state.unwrap(),
            ITEM,
            "no 'Title:' line in the PR text: the PR is titled feat: Issue 15"
        ),
        1
    );
}

/// The title rule of issue #32's tests: a conventional `feat:` or `fix:` title.
const TITLE_RULE: &str = "^(feat|fix): ";

/// `state`'s Worker after a resume landed: working, nothing pending.
pub(super) fn resume_landed(mut state: HudState) -> HudState {
    let worker = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.pending = None;
    worker.state = WorkerState::Working;
    state
}

/// acme-demo-15 under [`TITLE_RULE`], pushed with the title "Sort the list": its session is
/// asked for its PR text again.
fn asked_for_a_title() -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = running();
    let ruled = with_rows(&state, json!({ "prTitlePattern": TITLE_RULE }));
    let at_push = apply_at(&ruled, &inbox, &ready(SHA))
        .unwrap()
        .state
        .unwrap();
    (
        apply_at(&at_push, &inbox, &pushed(landed())).unwrap(),
        inbox,
    )
}

/// Issue #32: a title that fails the Setup's PR title pattern asks the same session for its PR
/// text before the PR opens; its answer at the same commit publishes again with the new title
/// over the old body.
#[test]
fn a_title_that_fails_the_rule_asks_the_worker_then_opens_with_its_new_title() {
    let (asked, inbox) = asked_for_a_title();

    let why = format!("the PR title 'Sort the list' does not match {TITLE_RULE}");
    let text = match stop_of(&asked).1 {
        Some(Work::Resume { text, .. }) => text.clone(),
        other => panic!("a resume: {other:?}"),
    };
    assert_eq!(
        text,
        crate::domain::publish::pr_text_message(&why, Some(TITLE_RULE))
    );
    assert!(
        !asked
            .work
            .iter()
            .any(|work| matches!(work, Work::OpenPr { .. })),
        "no PR opens yet"
    );
    let waits = resume_landed(asked.state.unwrap());
    assert_eq!(
        lines_of(
            &waits,
            ITEM,
            &format!("PR text asked at 3f9a2c1d4e5f: {why}")
        ),
        1
    );

    let answer = polled(
        ended_row(),
        &format!("Title: feat: sort the list\nREADY: {SHA}"),
        None,
    );
    let again = apply_at(&waits, &inbox, &answer).unwrap();

    assert_eq!(
        again.work,
        vec![push(), turn_end_stop()],
        "no second checks run"
    );
    let open = apply_at(&again.state.unwrap(), &inbox, &pushed(landed())).unwrap();
    let (_, _, _, title, body) = open_of(&open);
    assert_eq!(
        (title, body),
        ("feat: sort the list", "It sorts by name.\n\nCloses #15")
    );
}

/// Issue #32: asked once at a commit, a title that still fails the rule opens the PR with a
/// line (its CI's title check, when the Setup names one, edits it later).
#[test]
fn a_title_that_still_fails_the_rule_opens_the_pr_with_a_line() {
    let (asked, inbox) = asked_for_a_title();
    let waits = resume_landed(asked.state.unwrap());
    let answer = polled(ended_row(), &format!("Title: Sort it\nREADY: {SHA}"), None);
    let again = apply_at(&waits, &inbox, &answer).unwrap();

    let open = apply_at(&again.state.unwrap(), &inbox, &pushed(landed())).unwrap();

    let (_, _, _, title, _) = open_of(&open);
    assert_eq!(title, "Sort it");
    assert_eq!(
        lines_of(
            &open.state.unwrap(),
            ITEM,
            &format!("the PR title 'Sort it' does not match {TITLE_RULE}: the PR opens with it")
        ),
        1
    );
}

/// Issue #32: the opened PR gets the user as assignee and joins its issue's project; each
/// outcome is a line, never a block.
#[test]
fn the_opened_pr_is_assigned_and_added_to_the_project() {
    let (state, inbox) = opening();
    let done = apply_at(
        &state,
        &inbox,
        &super::result(
            START,
            WorkOutcome::PrOpened {
                item: item_id(ITEM),
                branch: BRANCH.to_owned(),
                opened: Ok(created()),
                reviewers: None,
                ai: None,
                moved: None,
                assigned: Some(Ok(WriteOutcome::Sent)),
                project: Some(Err("no project".to_owned())),
            },
        ),
    )
    .unwrap();

    let next = done.state.unwrap();
    assert_eq!(item_of(&next).class, Class::InReview);
    assert_eq!(lines_of(&next, ITEM, "assigned you to PR #40"), 1);
    assert_eq!(
        lines_of(
            &next,
            ITEM,
            "could not add PR #40 to the issue's project: no project"
        ),
        1
    );
}

// --- Issue #90: an Item whose result is not code ends done without a PR ---

/// The Worker's report of a result that is not code (issue #90): why, each write and each task
/// box it ticked, above its `READY:` at the commit it started on.
const NO_CODE_REPORT: &str = "No code: the epic asked only for its sub-issues.\n\
     Wrote: https://github.com/acme/demo/issues/41\n\
     Wrote: https://github.com/acme/demo/issues/42\n\
     Ticked: File the sub-issues";

/// acme-demo-15 after a `READY:` with [`NO_CODE_REPORT`]: it pushes.
fn pushing_no_code() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = running();
    let ready = polled(
        ended_row(),
        &format!("{NO_CODE_REPORT}\nREADY: {SHA}"),
        None,
    );
    let patch = apply_at(&state, &inbox, &ready).unwrap();
    (patch.state.unwrap(), inbox)
}

fn no_commits() -> WorkResult {
    pushed(PushOutcome::NoCommits {
        branch: OWN.to_owned(),
    })
}

/// Issue #90: a branch with no commit and a Worker that reported a result that is not code
/// ends the Item done without a PR: no open, one line per GitHub write and per ticked task box,
/// the rating marked "no code expected", and its Worker's worktree cleaned up against the
/// clone's `HEAD`, as an Item with no PR is.
#[test]
fn no_commits_with_a_no_code_report_ends_done_without_a_pr() {
    let (state, inbox) = pushing_no_code();

    let done = apply_at(&state, &inbox, &no_commits()).unwrap();

    assert_eq!(
        done.work,
        vec![Work::CleanUp {
            item: item_id(ITEM),
            name: WorkerName::new("gh-15").unwrap(),
            id: Some("fake-acme-demo-15".to_owned()),
            base: crate::domain::clean_up::Base::CloneHead,
            force: false,
        }]
    );
    let next = done.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.class, Class::Done);
    assert_eq!(item.pr, None);
    assert_eq!(
        item.next.as_deref(),
        Some("done without a PR: the epic asked only for its sub-issues.")
    );
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Done);
    for line in [
        "done without a PR: the epic asked only for its sub-issues.",
        "wrote https://github.com/acme/demo/issues/41",
        "wrote https://github.com/acme/demo/issues/42",
        "ticked File the sub-issues",
    ] {
        assert_eq!(lines_of(&next, ITEM, line), 1, "{line}");
    }
    let report = item.no_code.as_ref().unwrap();
    assert_eq!(
        report.writes,
        [
            "https://github.com/acme/demo/issues/41",
            "https://github.com/acme/demo/issues/42"
        ]
    );
    assert_eq!(report.ticked, ["File the sub-issues"]);
    assert!(item.rating.as_ref().unwrap().no_code, "no code expected");
}

/// Issue #90: a branch with no commit and a Worker that reported no such result expected code:
/// the Item still blocks at the publish, and `retry` publishes again.
#[test]
fn no_commits_without_a_no_code_report_still_blocks() {
    let (state, inbox) = pushing();

    let blocked = apply_at(&state, &inbox, &no_commits()).unwrap();

    assert_eq!(blocked.work, Vec::new());
    let next = blocked.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.class, Class::Blocked);
    let reason = "no commits on worktree-gh-15: the Worker reported no result without code";
    assert_eq!(item.next.as_deref(), Some(reason));
    assert_eq!(item.no_code, None);
    assert!(!item.rating.as_ref().unwrap().no_code);

    let (doc_id, retry) = command("retry", Some(ITEM));
    let again = taken_patch(&next, &inbox, &doc_id, &retry);

    assert_eq!(again.work, vec![push()]);
}

// --- Issue #88: the PR body follows the repository's PR template ---

/// A template with a test section and a footer under a thematic break.
const TEMPLATE: &str =
    "## Summary\n\n<!-- What and why. -->\n\n## Test plan\n\n---\nMade with care.";

pub(super) fn landed_with(template: &str) -> PushOutcome {
    PushOutcome::Pushed {
        branch: BRANCH.to_owned(),
        head: HEAD.to_owned(),
        committed_on: None,
        template: Some(template.to_owned()),
    }
}

/// acme-demo-15 after its `READY:` with `text` above it, in a repository with no Check.
pub(super) fn pushing_text(text: &str) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = running();
    let ended = polled(ended_row(), &format!("{text}\nREADY: {SHA}"), None);
    let patch = apply_at(&state, &inbox, &ended).unwrap();
    (patch.state.unwrap(), inbox)
}

#[test]
fn the_body_follows_the_template_and_its_footer_is_last() {
    let (state, inbox) = pushing_text(
        "Title: Sort the list\n\n## Summary\n\nIt sorts by name.\n\n## Test plan\n\nUnit \
         tests.\n\n---\nMade with care.",
    );

    let patch = apply_at(&state, &inbox, &pushed(landed_with(TEMPLATE))).unwrap();

    let (_, _, _, _, body) = open_of(&patch);
    assert_eq!(
        body,
        "## Summary\n\nIt sorts by name.\n\n## Test plan\n\nUnit tests.\n\nCloses #15\n\n\
         ---\nMade with care."
    );
    assert!(item_of(&patch.state.unwrap()).pr_template.is_some());
}

/// The body's headings against the template's, before the open: one `pr-text:` message per
/// commit; after it, the open fits the body to the template.
#[test]
fn headings_out_of_the_templates_order_ask_for_the_pr_text_once() {
    let text = "Title: Sort the list\n\n## Test plan\n\nUnit tests.\n\n## Summary\n\nIt \
                sorts.\n\n## Extra\n\nMore.\n\n---\nMade with care.";
    let (state, inbox) = pushing_text(text);

    let asked = apply_at(&state, &inbox, &pushed(landed_with(TEMPLATE))).unwrap();

    let message = match stop_of(&asked).1 {
        Some(Work::Resume { text, .. }) => text.clone(),
        other => panic!("a resume: {other:?}"),
    };
    assert!(message.starts_with("pr-text: "), "{message}");
    assert!(
        message.contains("the heading 'Extra' is not in the template"),
        "{message}"
    );
    assert!(
        message.contains("the headings are not in the template's order"),
        "{message}"
    );

    // The same PR text again at the same commit: the open fits it, no second ask.
    let again = resume_landed(asked.state.unwrap());
    // The Worker answers with its headings still out of order.
    let answered = polled(
        ended_row(),
        &format!("{}\nREADY: {SHA}", text.replace("More.", "More, still.")),
        None,
    );
    let republish = apply_at(&again, &inbox, &answered).unwrap();
    assert_eq!(republish.work, vec![push(), turn_end_stop()]);
    let opened = apply_at(
        &republish.state.unwrap(),
        &inbox,
        &pushed(landed_with(TEMPLATE)),
    )
    .unwrap();
    let (_, _, _, _, body) = open_of(&opened);
    assert_eq!(
        body,
        "## Summary\n\nIt sorts.\n\n**Extra**\n\nMore, still.\n\n## Test plan\n\nUnit tests.\n\n\
         Closes #15\n\n---\nMade with care."
    );
}

// --- Issue #130: the Setup's footer line and the summary above the template ---

/// The footer line the repository's PR rules ask for.
const FOOTER: &str = "Signed by the team.";

/// The `pr-text:` message among `patch`'s work.
fn asked_text(patch: &Patch) -> String {
    match stop_of(patch).1 {
        Some(Work::Resume { text, .. }) => text.clone(),
        other => panic!("a resume: {other:?}"),
    }
}

/// With the Setup's `prFooter` and no template, a body without the line asks the Worker for its
/// PR text once, naming the line; after that the open ends the body with it.
#[test]
fn the_setups_footer_line_asks_for_the_pr_text_once_and_ends_the_body() {
    let (state, inbox) = pushing_text("Title: Sort the list\n\nIt sorts.\n\nMade by a tool.");
    let state = with_rows(&state, json!({"prFooter": FOOTER}));

    let asked = apply_at(&state, &inbox, &pushed(landed())).unwrap();

    let message = asked_text(&asked);
    assert!(message.starts_with("pr-text: "), "{message}");
    assert!(
        message.contains("the footer line 'Signed by the team.' is missing"),
        "{message}"
    );

    let again = resume_landed(asked.state.unwrap());
    let answered = polled(
        ended_row(),
        &format!("Title: Sort the list\n\nIt sorts, still.\nREADY: {SHA}"),
        None,
    );
    let republish = apply_at(&again, &inbox, &answered).unwrap();
    let opened = apply_at(&republish.state.unwrap(), &inbox, &pushed(landed())).unwrap();
    let (_, _, _, _, body) = open_of(&opened);
    assert_eq!(
        body,
        "It sorts, still.\n\nCloses #15\n\nSigned by the team."
    );
}

/// A body that ends with the Setup's footer line opens at once, the line last.
#[test]
fn a_body_with_the_setups_footer_line_opens_with_it_last() {
    let (state, inbox) = pushing_text(&format!("Title: Sort the list\n\nIt sorts.\n\n{FOOTER}"));
    let state = with_rows(&state, json!({"prFooter": FOOTER}));

    let patch = apply_at(&state, &inbox, &pushed(landed())).unwrap();

    let (_, _, _, _, body) = open_of(&patch);
    assert_eq!(body, "It sorts.\n\nCloses #15\n\nSigned by the team.");
}

/// A template whose first heading is a checklist: the summary goes above it.
const CHECKLIST_TEMPLATE: &str = "## Checklist\n\n- [ ] Tests pass\n\n## Test plan";

/// With a template, a body with no summary above its first heading asks the Worker for its PR
/// text once (no silent repair); after that it opens as it is.
#[test]
fn a_body_with_no_summary_above_the_template_asks_for_the_pr_text_once() {
    let text =
        "Title: Sort the list\n\n## Checklist\n\n- [x] Tests pass\n\n## Test plan\n\nUnit tests.";
    let (state, inbox) = pushing_text(text);

    let asked = apply_at(&state, &inbox, &pushed(landed_with(CHECKLIST_TEMPLATE))).unwrap();

    let message = asked_text(&asked);
    assert!(
        message.contains(crate::domain::pr_template::NO_SUMMARY),
        "{message}"
    );

    let again = resume_landed(asked.state.unwrap());
    // The Worker answers with still no summary.
    let answered = polled(
        ended_row(),
        &format!(
            "{}\nREADY: {SHA}",
            text.replace("Unit tests.", "Unit tests, still.")
        ),
        None,
    );
    let republish = apply_at(&again, &inbox, &answered).unwrap();
    assert_eq!(republish.work, vec![push(), turn_end_stop()]);
    let opened = apply_at(
        &republish.state.unwrap(),
        &inbox,
        &pushed(landed_with(CHECKLIST_TEMPLATE)),
    )
    .unwrap();
    let (_, _, _, _, body) = open_of(&opened);
    assert_eq!(
        body,
        "## Checklist\n\n- [x] Tests pass\n\n## Test plan\n\nUnit tests, still.\n\nCloses #15"
    );
}
