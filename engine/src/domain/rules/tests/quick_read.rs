//! Review desk Task 8: the quick read's rules. A review item's change facts are read at each
//! new head with no token, before Start too; after Start, its read by rule is stored with no
//! work, or one quick read goes out on its Tie's machine once its repository is connected and
//! its clone is there. A read is stored at the item's head only, a failed one with its error.

use super::review_connect::{api, applied_on, carded_on, clone_on, started_on, taken_on};
use super::review_start::{HEAD, review_mut, review_row, searched};
use super::*;

use crate::domain::CloneCandidate;
use crate::domain::change_facts::{
    ChangeFacts, ChangeKind, ChangeType, ChangedFile, PrCommit, PrFiles,
};
use crate::domain::quick_read::{QuickRead, read_of, reading};
use crate::domain::repo_setup::SetupProposal;
use crate::domain::rules::in_context_on;
use crate::domain::rules::quick_read::{READ_BY_RULE, READ_FAILED};

/// A later push.
const NEWER: &str = "9e8d7c6b5a49382716059f8e7d6c5b4a39281706";

/// Each quick read of `work`: its item, head and machine.
fn quick_reads(work: &[Work]) -> Vec<(String, String, String)> {
    work.iter()
        .filter_map(|work| match work {
            Work::QuickRead { item, head, host } => {
                Some((item.to_string(), head.clone(), host.to_string()))
            }
            _ => None,
        })
        .collect()
}

/// Each change facts read of `work`: its item and head.
fn change_reads(work: &[Work]) -> Vec<(String, String)> {
    work.iter()
        .filter_map(|work| match work {
            Work::ReadChanges { item, head } => Some((item.to_string(), head.clone())),
            _ => None,
        })
        .collect()
}

/// A teammate's change of code, read whole at `head`.
fn code_facts(head: &str) -> ChangeFacts {
    ChangeFacts {
        head: head.to_owned(),
        kind: ChangeKind::Other,
        additions: 30,
        deletions: 10,
        files: 1,
        files_complete: true,
        bot_commits_only: false,
        major: None,
        security: None,
        bump_files: None,
        dev_dependencies: None,
    }
}

/// `state` with each of `items`' change facts read at its head.
fn facts_read(state: &mut HudState, items: &[&str]) {
    for item in items {
        let review = review_mut(state, item);
        review.changes = Some(code_facts(&review.head.clone()));
    }
}

fn cloned() -> [CloneCandidate; 1] {
    [clone_on("acme/api", "Laptop")]
}

/// acme/api#1 started at [`HEAD`] on a confirmed Setup with its clone on Laptop, its change
/// facts read: the state after Start and the inbox.
fn started() -> (Patch, HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = carded_on(vec![review_row("acme/api", 1)], true, &cloned());
    facts_read(&mut state, &["acme-api-1"]);
    let (patch, inbox) = started_on(&state, &inbox, &cloned());
    let after = patch.state.clone().unwrap();
    (patch, after, inbox)
}

fn landed(head: &str, outcome: Result<QuickRead, String>) -> WorkOutcome {
    WorkOutcome::QuickRead {
        item: item_id("acme-api-1"),
        head: head.to_owned(),
        outcome,
    }
}

fn a_read(head: &str) -> QuickRead {
    let answer = json!({
        "summary": "It retries a failed upload.",
        "risk": "low",
        "proposed": "approve",
        "draft": "",
    });
    read_of(&answer, head, false, &now()).unwrap()
}

fn read_of_item(state: &HudState, item: &str) -> Option<QuickRead> {
    state.items[&item_id(item)]
        .requested_review
        .as_ref()
        .unwrap()
        .read
        .clone()
}

fn newest_line(state: &HudState, item: &str) -> String {
    state.items[&item_id(item)]
        .history
        .values()
        .next_back()
        .cloned()
        .unwrap_or_default()
}

/// The search's read asks the change facts of each new head: a GitHub read, no token, before
/// any Start; a probe asks them again while they are not at the head, and no more after.
#[test]
fn a_new_head_reads_its_change_facts_before_start() {
    let (patch, state, inbox) = searched(vec![review_row("acme/api", 1)], true);
    assert_eq!(
        change_reads(&patch.work),
        [("acme-api-1".to_owned(), HEAD.to_owned())]
    );
    assert_eq!(quick_reads(&patch.work), []);
    assert!(
        !patch
            .work
            .iter()
            .any(crate::domain::rules::usage_hold::one_shot_call),
        "no token before Start: {:?}",
        patch.work
    );

    let mut pushed = state.clone();
    review_mut(&mut pushed, "acme-api-1").head = NEWER.to_owned();
    let probe = WorkOutcome::Probed { at: now() };
    let patch = apply_at(&pushed, &inbox, &result(START, probe.clone())).unwrap();
    assert_eq!(
        change_reads(&patch.work),
        [("acme-api-1".to_owned(), NEWER.to_owned())]
    );

    let mut read = state;
    facts_read(&mut read, &["acme-api-1"]);
    let patch = apply_at(&read, &inbox, &result(START, probe)).unwrap_or_default();
    assert_eq!(change_reads(&patch.work), []);
}

/// A read at the head stores its facts; a read of an older head is dropped, and a failed read
/// writes its line once.
#[test]
fn a_change_facts_read_is_stored_at_its_head() {
    let (_, state, inbox) = searched(vec![review_row("acme/api", 1)], true);
    let files = |head: &str| PrFiles {
        head: head.to_owned(),
        changed_files: 1,
        files: vec![ChangedFile {
            path: "src/upload.rs".to_owned(),
            additions: 30,
            deletions: 10,
            change_type: ChangeType::Modified,
        }],
        commits: vec![PrCommit {
            message: "Retry the upload".to_owned(),
            signed_by_github_for: None,
            author_login: Some("teammate-a".to_owned()),
        }],
        commits_complete: true,
        body: String::new(),
        labels: Vec::new(),
    };
    let read = |outcome| WorkOutcome::ChangesRead {
        item: item_id("acme-api-1"),
        outcome,
    };

    let patch = apply_at(&state, &inbox, &result(START, read(Ok(files(HEAD))))).unwrap();
    let after = patch.state.unwrap();
    let review = after.items[&item_id("acme-api-1")]
        .requested_review
        .as_ref()
        .unwrap();
    assert_eq!(review.changes, Some(code_facts(HEAD)));

    let older = apply_at(&state, &inbox, &result(START, read(Ok(files(NEWER)))));
    assert!(
        older
            .and_then(|patch| patch.state)
            .is_none_or(|next| next.items[&item_id("acme-api-1")]
                .requested_review
                .as_ref()
                .unwrap()
                .changes
                .is_none()),
        "facts of another head are dropped"
    );

    let failed = read(Err("GitHub said 502".to_owned()));
    let patch = apply_at(&state, &inbox, &result(START, failed.clone())).unwrap();
    let after = patch.state.unwrap();
    assert_eq!(
        newest_line(&after, "acme-api-1"),
        "change facts not read: GitHub said 502"
    );
    let again = apply_at(&after, &inbox, &result(START, failed));
    assert!(
        again.and_then(|patch| patch.state).is_none(),
        "one line in a row"
    );
}

#[test]
fn start_sends_one_quick_read_per_review_item() {
    let rows = vec![review_row("acme/api", 1), review_row("acme/api", 2)];
    let (mut state, inbox) = carded_on(rows, true, &cloned());
    facts_read(&mut state, &["acme-api-1", "acme-api-2"]);
    assert_eq!(
        quick_reads(&state_work(&state, &inbox)),
        [],
        "nothing before Start"
    );

    let (patch, _) = started_on(&state, &inbox, &cloned());

    assert_eq!(
        quick_reads(&patch.work),
        [
            (
                "acme-api-1".to_owned(),
                HEAD.to_owned(),
                "Laptop".to_owned()
            ),
            (
                "acme-api-2".to_owned(),
                HEAD.to_owned(),
                "Laptop".to_owned()
            ),
        ]
    );
    let after = patch.state.unwrap();
    assert!(reading(&after, &item_id("acme-api-1")));
}

/// The work a Settled of `state` sends, the clone on Laptop.
fn state_work(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Vec<Work> {
    applied_on(state, inbox, WorkOutcome::Settled, &cloned()).work
}

/// The Tie `Order` of Desk reads on Desk, though Laptop holds a clone too.
#[test]
fn the_read_runs_on_the_ties_machine() {
    let both = [clone_on("acme/api", "Laptop"), clone_on("acme/api", "Desk")];
    let (mut state, mut inbox) = carded_on(vec![review_row("acme/api", 1)], true, &both);
    facts_read(&mut state, &["acme-api-1"]);
    let tie: InboxDoc = serde_json::from_value(json!({
        "kind": "repoSetup", "repo": "acme/api",
        "rows": {"machines": {"kind": "order", "machines": ["Desk"]}},
        "at": "2026-11-01T09:00:00.000Z", "doneAt": "2026-11-01T09:00:01.000Z", "note": null
    }))
    .unwrap();
    inbox.insert(id("1793534400000-repoSetup-t"), tie);

    let (patch, _) = started_on(&state, &inbox, &both);

    assert_eq!(
        quick_reads(&patch.work),
        [("acme-api-1".to_owned(), HEAD.to_owned(), "Desk".to_owned())]
    );
}

/// A plain Dependabot bump the facts admit is read by rule at Start: stored, with no call.
#[test]
fn a_read_by_rule_sends_no_call() {
    let (mut state, inbox) = carded_on(vec![review_row("acme/api", 1)], true, &cloned());
    let review = review_mut(&mut state, "acme-api-1");
    review.author = "dependabot[bot]".to_owned();
    review.author_is_bot = true;
    review.changes = Some(ChangeFacts {
        kind: ChangeKind::Bump,
        bot_commits_only: true,
        major: Some(false),
        security: Some(false),
        ..code_facts(HEAD)
    });

    let (patch, _) = started_on(&state, &inbox, &cloned());

    assert_eq!(quick_reads(&patch.work), []);
    let after = patch.state.unwrap();
    let read = read_of_item(&after, "acme-api-1").unwrap();
    assert!(read.by_rule);
    assert_eq!(read.head, HEAD);
    assert_eq!(newest_line(&after, "acme-api-1"), READ_BY_RULE);
    assert!(!reading(&after, &item_id("acme-api-1")));
    assert_eq!(quick_reads(&state_work(&after, &inbox)), []);
}

#[test]
fn a_kept_read_sends_no_call() {
    let (_, state, inbox) = started();
    let patch = applied_on(&state, &inbox, landed(HEAD, Ok(a_read(HEAD))), &cloned());
    let after = patch.state.unwrap();
    assert_eq!(read_of_item(&after, "acme-api-1"), Some(a_read(HEAD)));
    assert_eq!(newest_line(&after, "acme-api-1"), "quick read: low risk");
    assert!(!reading(&after, &item_id("acme-api-1")));

    assert_eq!(quick_reads(&patch.work), []);
    assert_eq!(quick_reads(&state_work(&after, &inbox)), []);
}

/// A push after the read reads nothing by itself: the next Start opens the new head.
#[test]
fn a_moved_head_reads_again_only_at_the_next_start() {
    let (_, state, inbox) = started();
    let mut state = applied_on(&state, &inbox, landed(HEAD, Ok(a_read(HEAD))), &cloned())
        .state
        .unwrap();
    let review = review_mut(&mut state, "acme-api-1");
    review.head = NEWER.to_owned();
    review.changes = Some(code_facts(NEWER));

    assert_eq!(quick_reads(&state_work(&state, &inbox)), []);
    assert!(!reading(&state, &item_id("acme-api-1")));

    // What the next Start stores.
    review_mut(&mut state, "acme-api-1")
        .started
        .as_mut()
        .unwrap()
        .head = NEWER.to_owned();
    assert_eq!(
        quick_reads(&state_work(&state, &inbox)),
        [(
            "acme-api-1".to_owned(),
            NEWER.to_owned(),
            "Laptop".to_owned()
        )]
    );
}

/// The clone, the Setup read and the user's confirm come first; the read goes at the confirm.
#[test]
fn a_quick_read_waits_for_the_setup_and_the_clone() {
    let (mut state, inbox) = carded_on(vec![review_row("acme/api", 1)], false, &[]);
    facts_read(&mut state, &["acme-api-1"]);
    let (patch, inbox) = started_on(&state, &inbox, &[]);
    assert_eq!(quick_reads(&patch.work), []);
    let state = patch.state.unwrap();
    assert!(
        !reading(&state, &item_id("acme-api-1")),
        "waits for its clone"
    );

    let patch = applied_on(&state, &inbox, WorkOutcome::Settled, &cloned());
    assert_eq!(quick_reads(&patch.work), [], "the Setup is not read yet");
    let state = patch.state.unwrap();

    let read = WorkOutcome::SetupRead {
        repo: api(),
        outcome: Ok(SetupProposal::default()),
    };
    let patch = applied_on(&state, &inbox, read, &cloned());
    assert_eq!(quick_reads(&patch.work), [], "the setup card waits");
    let state = patch.state.unwrap();

    let (_, doc) = answer_to(&state, &qid("setup-acme--api"), "Looks right");
    let (patch, _) = taken_on(
        &state,
        &inbox,
        (&id("1793534400400-answer-setup"), &doc),
        &cloned(),
    );
    assert_eq!(
        quick_reads(&patch.work),
        [(
            "acme-api-1".to_owned(),
            HEAD.to_owned(),
            "Laptop".to_owned()
        )]
    );
}

#[test]
fn the_pause_holds_a_quick_read() {
    let (mut state, inbox) = carded_on(vec![review_row("acme/api", 1)], true, &cloned());
    facts_read(&mut state, &["acme-api-1"]);
    state.workspace.paused = Some(serde_json::from_value(json!({"at": NOW})).unwrap());

    let (patch, _) = started_on(&state, &inbox, &cloned());

    assert_eq!(quick_reads(&patch.work), []);
    let after = patch.state.unwrap();
    let held = &after.workspace.paused.as_ref().unwrap().held;
    assert_eq!(quick_reads(held).len(), 1, "{held:?}");
    assert_eq!(
        after.items[&item_id("acme-api-1")].next.as_deref(),
        Some("paused: reads the PR after Resume")
    );
    assert!(!reading(&after, &item_id("acme-api-1")));
}

#[test]
fn the_usage_hold_holds_a_quick_read() {
    let (state, inbox) = carded_on(vec![review_row("acme/api", 1)], true, &cloned());
    let mut state = with_reading(state, Some(97), None, NOW);
    facts_read(&mut state, &["acme-api-1"]);

    let (patch, _) = started_on(&state, &inbox, &cloned());

    assert_eq!(quick_reads(&patch.work), []);
    let after = patch.state.unwrap();
    assert_eq!(quick_reads(&after.workspace.usage_held.held).len(), 1);
    assert_eq!(
        after.items[&item_id("acme-api-1")].next.as_deref(),
        Some("usage above 95 %: reads the PR when usage drops")
    );
    assert!(!reading(&after, &item_id("acme-api-1")));
}

/// A read that lands after a push is of a head the item no longer has: dropped.
#[test]
fn a_read_for_an_older_head_is_dropped() {
    let (_, mut state, inbox) = started();
    review_mut(&mut state, "acme-api-1").head = NEWER.to_owned();

    let patch = applied_on(&state, &inbox, landed(HEAD, Ok(a_read(HEAD))), &cloned());

    let after = patch.state.unwrap_or(state);
    assert_eq!(read_of_item(&after, "acme-api-1"), None);
}

/// A failed read is stored with its error and no proposal, writes its line, and sends no call
/// again by itself.
#[test]
fn a_failed_read_is_stored_with_its_error() {
    let (_, state, inbox) = started();

    let patch = applied_on(
        &state,
        &inbox,
        landed(HEAD, Err("timed out".to_owned())),
        &cloned(),
    );

    let after = patch.state.unwrap();
    let read = read_of_item(&after, "acme-api-1").unwrap();
    assert_eq!(read.error.as_deref(), Some("timed out"));
    assert_eq!(read.proposed, None);
    assert_eq!(read.head, HEAD);
    assert_eq!(
        newest_line(&after, "acme-api-1"),
        format!("{READ_FAILED}timed out")
    );
    assert!(!crate::domain::quick_read::kept(
        &after.items[&item_id("acme-api-1")]
    ));
    assert_eq!(quick_reads(&patch.work), []);
    assert_eq!(quick_reads(&state_work(&after, &inbox)), []);
}

// Fix round 1.

/// A later time, for a second Start.
const LATER: &str = "2026-11-01T12:05:00.000Z";

/// The open Reviews start cards of `state`.
fn open_cards(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Vec<QuestionId> {
    state
        .questions
        .iter()
        .filter(|(id, question)| crate::domain::start_card::is_gate(id, question))
        .filter(|(id, question)| !crate::domain::hold::answered(id, question, inbox))
        .map(|(id, _)| id.clone())
        .collect()
}

/// The rows' Items of the card `card` of `state`.
fn rows_of(state: &HudState, card: &QuestionId) -> Vec<String> {
    let Question::Start { rows, .. } = &state.questions[card] else {
        panic!("{:?}", state.questions[card]);
    };
    rows.iter().map(|row| row.item.to_string()).collect()
}

/// A failed read blocks every dispatch until the next Start; that card lists its row, and its
/// Start pays for exactly one new read.
#[test]
fn a_failed_read_is_read_again_at_the_next_start() {
    let (_, state, inbox) = started();
    let failed = landed(HEAD, Err("hit the usage limit".to_owned()));
    let mut state = applied_on(&state, &inbox, failed, &cloned()).state.unwrap();
    for _ in 0..2 {
        assert_eq!(quick_reads(&state_work(&state, &inbox)), [], "no paid loop");
    }

    // A new request asks the next card, over every row that waits on the user.
    let mut item: crate::domain::Item = crate::domain::board::item_of(&review_row("acme/api", 2));
    item.batch = Some(first_batch());
    state.items.insert(item_id("acme-api-2"), item);
    let patch = applied_on(&state, &inbox, WorkOutcome::Settled, &cloned());
    let state = patch.state.unwrap();
    let [card] = &open_cards(&state, &inbox)[..] else {
        panic!("{:?}", open_cards(&state, &inbox));
    };
    assert!(
        rows_of(&state, card).contains(&"acme-api-1".to_owned()),
        "{:?}",
        rows_of(&state, card)
    );

    let (_, doc) = answer_to(&state, card, "Start");
    let doc_id = id("1793534700000-answer-again");
    let mut docs = inbox.clone();
    docs.insert(doc_id.clone(), doc.clone());
    let taking = in_context_on(&at(LATER), &cloned(), &machines_up(true), |ctx| {
        take(&state, &docs, &doc_id, &doc, ctx, BoardCommit::Landed)
    });
    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}");
    };
    assert_eq!(
        quick_reads(&patch.work),
        [(
            "acme-api-1".to_owned(),
            HEAD.to_owned(),
            "Laptop".to_owned()
        )],
        "one new read, of the failed row only (#2 has no change facts yet)"
    );
    let after = patch.state.unwrap();
    assert!(reading(&after, &item_id("acme-api-1")));
}

/// Laptop, ticked, up or down.
fn machines_up(up: bool) -> Vec<crate::domain::Machine> {
    vec![crate::domain::Machine {
        name: crate::domain::HostName::new("Laptop").unwrap(),
        agents_at_once: 1,
        up,
        ticked: true,
        account: crate::domain::AccountFit::Same,
        low: None,
    }]
}

/// While no machine of the Tie that is up holds the clone, nothing is sent, the item is not
/// reading and its `next` says what it waits for; the machine back up sends the read.
#[test]
fn a_read_with_no_machine_up_says_what_it_waits_for() {
    use crate::domain::quick_read::WAITS_FOR_A_MACHINE;

    let (_, state, inbox) = started();
    let settle = |state: &HudState, up: bool| {
        in_context_on(&now(), &cloned(), &machines_up(up), |ctx| {
            apply(state, &inbox, &result(START, WorkOutcome::Settled), ctx)
        })
        .unwrap_or_default()
    };

    let down = settle(&state, false);
    assert_eq!(quick_reads(&down.work), []);
    let state = down.state.unwrap();
    assert_eq!(
        state.items[&item_id("acme-api-1")].next.as_deref(),
        Some(WAITS_FOR_A_MACHINE)
    );
    assert!(!reading(&state, &item_id("acme-api-1")));

    let up = settle(&state, true);
    assert_eq!(quick_reads(&up.work).len(), 1);
    let state = up.state.unwrap();
    assert_ne!(
        state.items[&item_id("acme-api-1")].next.as_deref(),
        Some(WAITS_FOR_A_MACHINE)
    );
}

/// Before its change facts are read at the head, an opened item is not reading: no read goes.
#[test]
fn an_item_waiting_for_its_change_facts_is_not_reading() {
    let (mut state, inbox) = carded_on(vec![review_row("acme/api", 1)], true, &cloned());
    review_mut(&mut state, "acme-api-1").changes = Some(code_facts(NEWER));
    let (patch, _) = started_on(&state, &inbox, &cloned());
    assert_eq!(quick_reads(&patch.work), []);
    assert!(!reading(&patch.state.unwrap(), &item_id("acme-api-1")));
}
