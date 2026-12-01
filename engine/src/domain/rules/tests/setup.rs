//! User-flow P1 Task 4 (spec §5.3, §10 rule 2; board 3.5, Decision D1): a repository is
//! connected by its first Item or a `repoSetup` doc, its Setup is read, the setup card asks
//! "How Jarvis works in <repo>", and its Items wait for the card's Looks right.

use super::*;
use crate::domain::dispatch::WAITS_FOR_THE_SETUP;
use crate::domain::repo_setup::{
    Command, SetupProposal, SetupRow, SetupSource, SetupState, setup_of,
};
use crate::domain::setup_card::{RowSource, SetupCard, SetupCardRow};

/// A later clock than [`NOW`], for a card asked again.
const LATER: &str = "2026-11-01T12:05:00.000Z";

fn demo() -> RepoName {
    RepoName::new("acme/demo").unwrap()
}

fn card_id() -> QuestionId {
    qid("setup-acme--demo")
}

/// What the read of acme/demo proposes: `npm ci` found in `package-lock.json`, `npm test`
/// proposed by the setup call.
fn proposal() -> SetupProposal {
    let mut proposal = SetupProposal::default();
    proposal.setup.install = Some(Command::parse("npm ci").unwrap());
    proposal.setup.checks = Some(vec![Command::parse("npm test").unwrap()]);
    proposal.sources.insert(
        SetupRow::Install,
        SetupSource::Found {
            file: "package-lock.json".to_owned(),
        },
    );
    proposal
}

fn read_of(outcome: Result<SetupProposal, String>) -> WorkResult {
    result(
        START,
        WorkOutcome::SetupRead {
            repo: demo(),
            outcome,
        },
    )
}

/// The repositories `work` reads the Setup of.
fn reads(work: &[Work]) -> Vec<&str> {
    work.iter()
        .filter_map(|work| match work {
            Work::ReadSetup { repo } => Some(repo.as_str()),
            _ => None,
        })
        .collect()
}

fn setup_state(state: &HudState) -> SetupState {
    state.repos[&demo()].state
}

/// [`past_gate`] with acme/demo's entry at `setup` and no proposal.
fn past_gate_with(setup: SetupState) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = past_gate();
    let entry = state.repos.get_mut(&demo()).unwrap();
    entry.state = setup;
    // Not read yet: no proposal (`begin`'s Review row without reviewers is a test default).
    entry.proposal = None;
    (state, inbox)
}

/// [`past_gate`] with acme/demo read: `proposed`, its card asked at [`NOW`], its Items held.
fn proposed_past_gate() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = past_gate_with(SetupState::Reading);
    let patch = apply_at(&state, &inbox, &read_of(Ok(proposal()))).unwrap();
    (patch.state.unwrap(), inbox)
}

/// Takes `doc` (id `doc_id`) on `state` at `when`: the taken patch.
fn taken_at(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (doc_id, doc): (&InboxId, &InboxDoc),
    when: &str,
) -> Patch {
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), doc.clone());
    let taking = in_context(&at(when), &[], |ctx| {
        take(state, &inbox, doc_id, doc, ctx, BoardCommit::Landed)
    });
    match taking {
        Some(Taking::Taken(patch)) => patch,
        other => panic!("{other:?}"),
    }
}

/// A `repoSetup` doc of `repo` setting `rows`, untaken.
fn setup_doc(repo: &str, rows: &Value) -> (InboxId, InboxDoc) {
    let doc = serde_json::from_value(json!({"kind": "repoSetup", "repo": repo, "rows": rows,
        "at": NOW, "doneAt": null, "note": null}))
    .unwrap();
    (id("1793534400400-repoSetup-s"), doc)
}

/// The setup card in `state`.
fn card_in(state: &HudState) -> (&Question, &SetupCard) {
    let question = &state.questions[&card_id()];
    let Question::Choice {
        setup: Some(card), ..
    } = question
    else {
        panic!("{question:?}");
    };
    (question, card)
}

#[test]
fn a_first_item_connects_its_repository_and_reads_it() {
    let (state, inbox) = begin_unconnected(&HudState::default(), START);

    let patch = apply_at(
        &state,
        &inbox,
        &result(
            START,
            board(vec![row("acme/demo", 15), row("acme/demo", 16)]),
        ),
    )
    .unwrap();

    assert_eq!(reads(&patch.work), ["acme/demo"], "one read per repository");
    assert_eq!(
        rates(&patch),
        ["acme-demo-15", "acme-demo-16"],
        "no rating waits for the setup"
    );
    let next = patch.state.unwrap();
    assert_eq!(setup_state(&next), SetupState::Reading);
    assert_eq!(next.repos[&demo()].connected_at, now());
    assert_eq!(next.repos[&demo()].proposal, None);

    // A later Item of another repository connects that one in its own commit.
    let later = changed(
        &next,
        &inbox,
        change(vec![
            row("acme/demo", 15),
            row("acme/demo", 16),
            row("acme/api", 3),
        ]),
    );
    assert_eq!(reads(&later.work), ["acme/api"]);
    let later = later.state.unwrap();
    let api = RepoName::new("acme/api").unwrap();
    assert_eq!(later.repos[&api].state, SetupState::Reading);
    assert_eq!(setup_state(&later), SetupState::Reading, "read once");
}

/// The Setup tab's "Set up" sends an empty doc: it connects the repository. A live Run's task
/// reads it at once; with no work open at all (the first launch) it is read at once too, as no
/// Board commit is to come (P5-C10, user-flow P5 Task 17).
#[test]
fn a_set_up_doc_connects_its_repository() {
    let (doc_id, doc) = setup_doc("acme/web", &json!({}));
    let web = RepoName::new("acme/web").unwrap();

    let (live, inbox) = past_gate();
    let patch = taken_at(&live, &inbox, (&doc_id, &doc), NOW);
    assert_eq!(note_of_answer(&patch.inbox[&doc_id]), None);
    assert_eq!(reads(&patch.work), ["acme/web"]);
    assert_eq!(patch.state.unwrap().repos[&web].state, SetupState::Reading);

    let patch = taken_at(&HudState::default(), &BTreeMap::new(), (&doc_id, &doc), NOW);
    assert_eq!(patch.inbox[&doc_id].done_at(), Some(&now()));
    assert_eq!(reads(&patch.work), ["acme/web"]);
    assert_eq!(patch.state.unwrap().repos[&web].state, SetupState::Reading);

    // A batch open before its Board commit: the doc connects it `unset`, and the Board commit reads it.
    let (begun, mut inbox) = begin_unconnected(&HudState::default(), START);
    inbox.insert(doc_id.clone(), doc.clone());
    let taking = in_context(&at(NOW), &[], |ctx| {
        take(&begun, &inbox, &doc_id, &doc, ctx, BoardCommit::Awaited)
    });
    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}");
    };
    assert!(reads(&patch.work).is_empty(), "{:?}", patch.work);
    let unset = patch.state.unwrap();
    assert_eq!(unset.repos[&web].state, SetupState::Unset);
    inbox.extend(patch.inbox);
    let patch = apply_at(&unset, &inbox, &result(START, board(Vec::new()))).unwrap();
    assert_eq!(reads(&patch.work), ["acme/web"]);
    assert_eq!(patch.state.unwrap().repos[&web].state, SetupState::Reading);
}

#[test]
fn a_read_setup_asks_the_card_once() {
    let (state, inbox) = past_gate_with(SetupState::Reading);

    let patch = apply_at(&state, &inbox, &read_of(Ok(proposal()))).unwrap();

    assert_eq!(patch.asked, vec![card_id()]);
    let next = patch.state.unwrap();
    assert_eq!(setup_state(&next), SetupState::Proposed);
    assert_eq!(next.repos[&demo()].proposal, Some(proposal()));
    let (question, card) = card_in(&next);
    let Question::Choice {
        item,
        repo,
        question,
        recommended,
        options,
        evidence,
        asked_at,
        ..
    } = question
    else {
        unreachable!("a choice");
    };
    assert_eq!(
        (item, repo.as_deref(), question.as_str()),
        (&None, Some("acme/demo"), "How Jarvis works in acme/demo")
    );
    assert_eq!(options, &["Looks right", "Edit"]);
    assert_eq!(recommended.as_deref(), Some("Looks right"));
    assert_eq!(evidence, "found in package-lock.json");
    assert_eq!(asked_at, &now());
    assert_eq!(
        (&card.repo, card.no_tests, card.rows.len()),
        (&demo(), false, 10)
    );
    assert_eq!(
        card.rows[..2],
        [
            SetupCardRow {
                name: SetupRow::Install,
                value: json!("npm ci"),
                source: RowSource::Found,
                file: Some("package-lock.json".to_owned()),
            },
            SetupCardRow {
                name: SetupRow::Checks,
                value: json!(["npm test"]),
                source: RowSource::Proposed,
                file: None,
            },
        ]
    );
    let dev_server = &card.rows[3];
    assert_eq!(
        (dev_server.name, &dev_server.value, dev_server.source),
        (SetupRow::DevServer, &Value::Null, RowSource::Empty),
        "nothing found: set this or leave it"
    );
    let reviewers = &card.rows[6];
    assert_eq!(
        (reviewers.name, reviewers.source),
        (SetupRow::Reviewers, RowSource::Default)
    );

    // The same read again asks nothing: the entry no longer reads.
    assert_eq!(apply_at(&next, &inbox, &read_of(Ok(proposal()))), None);
}

#[test]
fn looks_right_confirms_and_the_item_starts() {
    let (state, inbox) = proposed_past_gate();
    let (doc_id, doc) = answer_to(&state, &card_id(), "Looks right");

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(dispatches(&patch), ["acme-demo-15", "acme-demo-16"]);
    let next = patch.state.unwrap();
    assert_eq!(setup_state(&next), SetupState::Confirmed);
    let mut inbox = inbox;
    inbox.extend(patch.inbox);
    let setup = setup_of(&next, &inbox, "acme/demo");
    assert_eq!(
        setup.install.value.as_ref().map(ToString::to_string),
        Some("npm ci".to_owned()),
        "the proposal is the repository's layer now"
    );
    assert_eq!(
        setup.install.source,
        SetupSource::Found {
            file: "package-lock.json".to_owned()
        }
    );

    // A second device's Looks right comes too late.
    let (late_id, late) = answer_to(&state, &card_id(), "Looks right");
    let late_id = InboxId::new(format!("{late_id}-2")).unwrap();
    let patch = taken_patch(&next, &inbox, &late_id, &late);
    assert_eq!(note_of_any(&patch.inbox[&late_id]), Some("superseded"));
}

#[test]
fn a_start_waits_for_the_setup() {
    for setup in [SetupState::Unset, SetupState::Reading, SetupState::Proposed] {
        let (state, inbox) = past_gate_with(setup);

        let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

        assert_eq!(dispatches(&patch), Vec::<&str>::new(), "{setup:?}");
        let next = patch.state.unwrap();
        for item in ["acme-demo-15", "acme-demo-16"] {
            assert_eq!(
                next.items[&item_id(item)].next.as_deref(),
                Some(WAITS_FOR_THE_SETUP),
                "{setup:?} {item}"
            );
        }
        // A restart (an escalation, a retry, a message's branch start) waits too.
        assert_eq!(
            restart_room(
                &state,
                &inbox,
                &item_id("acme-demo-15"),
                false,
                &crate::domain::dispatch::Places::NONE
            ),
            Some(Held::Setup),
            "{setup:?}"
        );
    }
}

#[test]
fn edit_changes_nothing() {
    let (state, inbox) = proposed_past_gate();
    let (doc_id, doc) = answer_to(&state, &card_id(), "Edit");

    let patch = taken_at(&state, &inbox, (&doc_id, &doc), LATER);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(dispatches(&patch), Vec::<&str>::new());
    assert_eq!(patch.asked, Vec::<QuestionId>::new(), "no second notice");
    let next = patch.state.unwrap();
    assert_eq!(setup_state(&next), SetupState::Proposed);
    let (asked, card) = card_in(&next);
    assert_eq!(
        asked.asked_at(),
        &at(LATER),
        "asked again in place: still open"
    );
    assert_eq!(card, card_in(&state).1);

    // Looks right on the card as asked again confirms it, past the taken Edit.
    let mut inbox = inbox;
    inbox.extend(patch.inbox);
    let (right_id, right) = answer_to(&next, &card_id(), "Looks right");
    let right_id = InboxId::new(format!("{right_id}-2")).unwrap();
    let patch = taken_patch(&next, &inbox, &right_id, &right);
    assert_eq!(note_of_any(&patch.inbox[&right_id]), None);
    assert_eq!(
        setup_state(patch.state.as_ref().unwrap()),
        SetupState::Confirmed
    );
}

#[test]
fn a_settings_doc_confirms_and_supersedes_the_card() {
    let (state, inbox) = proposed_past_gate();
    let (doc_id, doc) = setup_doc("acme/demo", &json!({"prTemplate": "PR.md"}));

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(
        note_of_answer(&patch.inbox[&doc_id]),
        None,
        "the doc has no note"
    );
    assert_eq!(dispatches(&patch), ["acme-demo-15", "acme-demo-16"]);
    let next = patch.state.unwrap();
    assert_eq!(setup_state(&next), SetupState::Confirmed);
    assert!(!next.questions.contains_key(&card_id()), "the card is gone");

    // The card's answer that comes after it.
    let mut inbox = inbox;
    inbox.extend(patch.inbox);
    let (late_id, late) = answer_to(&state, &card_id(), "Looks right");
    let patch = taken_patch(&next, &inbox, &late_id, &late);
    assert_eq!(
        note_of_any(&patch.inbox[&late_id]),
        Some("confirmed in Settings")
    );
    assert_eq!(patch.state, None);
}

#[test]
fn a_failed_read_is_one_line_and_the_card_shows_defaults() {
    let (state, inbox) = past_gate_with(SetupState::Reading);
    let line = "could not read the setup of acme/demo: no host holds a clone";

    let patch = apply_at(
        &state,
        &inbox,
        &read_of(Err("no host holds a clone".to_owned())),
    )
    .unwrap();

    assert_eq!(patch.asked, vec![card_id()]);
    let next = patch.state.unwrap();
    assert_eq!(setup_state(&next), SetupState::Unset);
    for item in ["acme-demo-15", "acme-demo-16"] {
        assert_eq!(lines_of(&next, item, line), 1, "{item}");
    }
    let (question, card) = card_in(&next);
    assert!(
        matches!(question, Question::Choice { evidence, .. } if evidence == line),
        "{question:?}"
    );
    assert!(
        card.rows.iter().all(|row| row.source == RowSource::Empty),
        "every row: set this or leave it"
    );
    assert_eq!(card.rows[0].value, Value::Null, "the default install");
    assert_eq!(
        card.rows[6].value,
        json!({"kind": "codeowners"}),
        "the default reviewers"
    );

    // Looks right confirms it on the defaults.
    let (doc_id, doc) = answer_to(&next, &card_id(), "Looks right");
    let patch = taken_patch(&next, &inbox, &doc_id, &doc);
    let confirmed = patch.state.unwrap();
    assert_eq!(setup_state(&confirmed), SetupState::Confirmed);
    assert_eq!(confirmed.repos[&demo()].proposal, None);

    // So does Edit's way: the rows applied in Settings, and the card goes.
    let (doc_id, doc) = setup_doc("acme/demo", &json!({"checks": ["npm test"]}));
    let patch = taken_patch(&next, &inbox, &doc_id, &doc);
    let applied = patch.state.unwrap();
    assert_eq!(setup_state(&applied), SetupState::Confirmed);
    assert!(!applied.questions.contains_key(&card_id()));
}

/// Review Focus 4: a store whose repositories were never connected (schema 5) and a live
/// Worker: the Board commit connects the repository and reads it, the Worker goes on, and no
/// new start is made (a start in flight is handed out again, as its Worker is live).
#[test]
fn an_item_with_a_live_worker_keeps_it_while_its_repository_waits() {
    let (mut state, inbox) = running();
    state.repos.clear();
    let worker = worker_of(&state, "acme-demo-15").clone();

    let patch = apply_at(
        &state,
        &inbox,
        &resumed(
            vec![row("acme/demo", 15), row("acme/demo", 16)],
            &[("acme-demo-15", "h1"), ("acme-demo-16", "h2")],
        ),
    )
    .unwrap();

    assert_eq!(reads(&patch.work), ["acme/demo"]);
    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Stop { .. })),
        "{:?}",
        patch.work
    );
    // acme-demo-16's start was in flight when the engine stopped: it is handed out again as
    // the orphan it is (its Worker is live), and no new start is made.
    assert!(
        patch.work.iter().all(|work| match work {
            Work::Dispatch { item, orphan, .. } => item.as_str() == "acme-demo-16" && *orphan,
            _ => true,
        }),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(setup_state(&next), SetupState::Reading);
    assert_eq!(worker_of(&next, "acme-demo-15"), &worker);
}

/// A new Run's carry drops the card (it has no Item): the Board commit asks it again from
/// the entry, and reads again an entry whose read died with the Run before.
#[test]
fn a_new_run_asks_the_card_again_and_reads_what_no_task_reads() {
    let (mut state, _) = proposed_past_gate();
    state.workspace.last_mut().unwrap().state = BatchState::Closed;
    let api = RepoName::new("acme/api").unwrap();
    state.repos.get_mut(&api).unwrap().state = SetupState::Reading;
    let (begun, inbox) = begin_unconnected(&state, "1793534500000-start-b2");
    let next_run = "1793534500000-start-b2";

    let patch = apply_at(
        &begun,
        &inbox,
        &result(next_run, board(vec![row("acme/demo", 15)])),
    )
    .unwrap();

    assert_eq!(reads(&patch.work), ["acme/api"]);
    assert_eq!(patch.asked, vec![card_id()]);
    let next = patch.state.unwrap();
    assert_eq!(setup_state(&next), SetupState::Proposed);
    let (asked, card) = card_in(&next);
    assert_eq!(asked.asked_at(), &now());
    assert_eq!(card.rows[0].source, RowSource::Found);
}

/// An old store's Worker fails into its escalation while its repository waits for its
/// Setup: the restart is held (its Worker stopped, the Item `blocked`), and Looks right
/// releases it for `retry`, as an answered repository card does (Ruling 3C-P14).
#[test]
fn a_restart_held_for_the_setup_is_released_by_looks_right() {
    const TEXT: &str = "The column cannot go in.\nBLOCKED: the migration conflicts";
    let (mut state, inbox) = running_on_the_cell("c1/medium");
    state.repos.clear();

    let (failed, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), TEXT, None));

    assert_eq!(
        dispatches(&failed),
        Vec::<&str>::new(),
        "no escalation starts"
    );
    let held = failed.state.unwrap();
    let item = &held.items[&item_id("acme-demo-15")];
    assert_eq!(
        (item.class, item.next.as_deref()),
        (Class::Blocked, Some(WAITS_FOR_THE_SETUP))
    );
    let read = apply_at(&held, &inbox, &read_of(Ok(proposal()))).unwrap();
    let proposed = read.state.unwrap();
    let (doc_id, doc) = answer_to(&proposed, &card_id(), "Looks right");

    let patch = taken_patch(&proposed, &inbox, &doc_id, &doc);

    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(
        (item.class, item.next.as_deref()),
        (
            Class::Blocked,
            Some(crate::domain::dispatch::REPO_ANSWERED_RETRY)
        )
    );
}

// Fix round 1: Rulings R12 and R15, review minors 2, 3 and 6.

/// Ruling R12: a read that failed is not read again at a new Run's Board commit; its Items
/// stay held, and its card (dropped with the Run before) is asked again on the defaults.
#[test]
fn a_failed_read_is_not_read_again_at_each_run_start() {
    let (state, inbox) = past_gate_with(SetupState::Reading);
    let failed = apply_at(
        &state,
        &inbox,
        &read_of(Err("no host holds a clone".to_owned())),
    )
    .unwrap()
    .state
    .unwrap();
    let mut stopped = failed;
    stopped.workspace.last_mut().unwrap().state = BatchState::Closed;
    let next_run = "1793534500000-start-b2";
    let (begun, inbox) = begin_unconnected(&stopped, next_run);

    let patch = apply_at(
        &begun,
        &inbox,
        &result(next_run, board(vec![row("acme/demo", 15)])),
    )
    .unwrap();

    assert_eq!(
        reads(&patch.work),
        Vec::<&str>::new(),
        "no read at a Run start"
    );
    assert_eq!(patch.asked, vec![card_id()]);
    let next = patch.state.unwrap();
    assert_eq!(setup_state(&next), SetupState::Unset);
    let (_, card) = card_in(&next);
    assert!(card.rows.iter().all(|row| row.source == RowSource::Empty));
}

/// Ruling R12: a new Item of a repository whose read failed reads it again.
#[test]
fn a_new_item_reads_a_failed_repository_again() {
    let (state, inbox) = past_gate_with(SetupState::Reading);
    let failed = apply_at(
        &state,
        &inbox,
        &read_of(Err("no host holds a clone".to_owned())),
    )
    .unwrap()
    .state
    .unwrap();

    let patch = changed(
        &failed,
        &inbox,
        change(vec![
            row("acme/demo", 15),
            row("acme/demo", 16),
            row("acme/demo", 17),
        ]),
    );

    assert_eq!(reads(&patch.work), ["acme/demo"]);
    assert_eq!(
        setup_state(patch.state.as_ref().unwrap()),
        SetupState::Reading
    );
}

/// Ruling R15: the Setup tab's "Set up" (an empty doc) connects only: it confirms nothing,
/// and on a repository whose read failed it reads it again.
#[test]
fn an_empty_doc_never_confirms() {
    let (doc_id, doc) = setup_doc("acme/demo", &json!({}));
    let (state, inbox) = proposed_past_gate();
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);
    assert_eq!(patch.state, None, "a proposed repository stays proposed");
    assert_eq!(dispatches(&patch), Vec::<&str>::new());

    let (state, inbox) = past_gate_with(SetupState::Reading);
    let failed = apply_at(
        &state,
        &inbox,
        &read_of(Err("the hosts stopped".to_owned())),
    )
    .unwrap()
    .state
    .unwrap();
    let patch = taken_patch(&failed, &inbox, &doc_id, &doc);
    assert_eq!(
        reads(&patch.work),
        ["acme/demo"],
        "a new doc reads a failed read again"
    );
    assert_eq!(
        setup_state(patch.state.as_ref().unwrap()),
        SetupState::Reading
    );
}

/// Ruling R15 and review minor 2: a doc that sets a row confirms a repository still being
/// read. Ruling R18: the read that lands then adds a command (`npm ci`, `npm test`) the user
/// never saw, so the repository is `proposed` again and its card asks, the doc's row shown
/// SET HERE; its Items wait again.
#[test]
fn a_doc_confirms_while_the_read_runs_and_a_read_with_new_commands_asks_again() {
    let (state, inbox) = past_gate_with(SetupState::Reading);
    let (doc_id, doc) = setup_doc("acme/demo", &json!({"prTemplate": "PR.md"}));
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);
    assert_eq!(dispatches(&patch), ["acme-demo-15", "acme-demo-16"]);
    let confirmed = patch.state.unwrap();
    assert_eq!(setup_state(&confirmed), SetupState::Confirmed);
    let mut inbox = inbox;
    inbox.extend(patch.inbox);

    let read = apply_at(&confirmed, &inbox, &read_of(Ok(proposal()))).unwrap();

    assert_eq!(read.asked, vec![card_id()]);
    assert_eq!(dispatches(&read), Vec::<&str>::new());
    let next = read.state.unwrap();
    assert_eq!(setup_state(&next), SetupState::Proposed);
    let (_, card) = card_in(&next);
    let template = card
        .rows
        .iter()
        .find(|row| row.name == SetupRow::PrTemplate)
        .unwrap();
    assert_eq!(
        (&template.value, template.source),
        (&json!("PR.md"), RowSource::SetHere),
        "the doc's row wins on top"
    );
    assert_eq!(card.rows[0].source, RowSource::Found);
}

/// Ruling R18: a read that lands under a doc that sets every command it proposes adds no
/// command: stored quietly, the layer under the doc, no card.
#[test]
fn a_late_read_under_a_doc_that_adds_no_command_is_stored_quietly() {
    let (state, inbox) = past_gate_with(SetupState::Reading);
    let (doc_id, doc) = setup_doc(
        "acme/demo",
        &json!({"install": "npm ci", "checks": ["npm test"], "prTemplate": "PR.md"}),
    );
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);
    let confirmed = patch.state.unwrap();
    let mut inbox = inbox;
    inbox.extend(patch.inbox);

    let read = apply_at(&confirmed, &inbox, &read_of(Ok(proposal()))).unwrap();

    assert_eq!(read.asked, Vec::<QuestionId>::new(), "no card");
    let next = read.state.unwrap();
    assert_eq!(setup_state(&next), SetupState::Confirmed);
    assert_eq!(next.repos[&demo()].proposal, Some(proposal()));
    assert!(!next.questions.contains_key(&card_id()));
}

/// Ruling R18 (re-review Important): Looks right on a failed read's defaults card while a new
/// read runs; the read that lands brings commands the user never saw, so it asks again.
#[test]
fn a_late_read_after_looks_right_on_defaults_asks_again() {
    let (state, inbox) = past_gate_with(SetupState::Reading);
    let failed = apply_at(
        &state,
        &inbox,
        &read_of(Err("the hosts stopped".to_owned())),
    )
    .unwrap()
    .state
    .unwrap();
    let again = changed(
        &failed,
        &inbox,
        change(vec![
            row("acme/demo", 15),
            row("acme/demo", 16),
            row("acme/demo", 17),
        ]),
    )
    .state
    .unwrap();
    assert_eq!(setup_state(&again), SetupState::Reading);
    let (doc_id, doc) = answer_to(&again, &card_id(), "Looks right");
    let patch = taken_patch(&again, &inbox, &doc_id, &doc);
    let confirmed = patch.state.unwrap();
    assert_eq!(setup_state(&confirmed), SetupState::Confirmed);
    let mut inbox = inbox;
    inbox.extend(patch.inbox);

    let read = apply_at(&confirmed, &inbox, &read_of(Ok(proposal()))).unwrap();

    assert_eq!(read.asked, vec![card_id()]);
    let next = read.state.unwrap();
    assert_eq!(setup_state(&next), SetupState::Proposed);
    assert_eq!(next.repos[&demo()].proposal, Some(proposal()));
    let (_, card) = card_in(&next);
    assert_eq!(
        card.rows[0].value,
        json!("npm ci"),
        "the card shows the new proposal"
    );
    // The Items Looks right started keep their Workers; any next start waits for the answer.
    assert_eq!(
        restart_room(
            &next,
            &inbox,
            &item_id("acme-demo-15"),
            false,
            &crate::domain::dispatch::Places::NONE
        ),
        Some(Held::Setup)
    );
}

/// Review minor 3: after Looks right, a new Run drops the card; a late answer to it is
/// superseded, not "confirmed in Settings".
#[test]
fn a_late_answer_after_looks_right_is_superseded() {
    let (state, inbox) = proposed_past_gate();
    let (doc_id, doc) = answer_to(&state, &card_id(), "Looks right");
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);
    let mut confirmed = patch.state.unwrap();
    let mut inbox = inbox;
    inbox.extend(patch.inbox);
    confirmed.questions.remove(&card_id());

    let (late_id, late) = answer_to(&state, &card_id(), "Looks right");
    let late_id = InboxId::new(format!("{late_id}-2")).unwrap();
    let patch = taken_patch(&confirmed, &inbox, &late_id, &late);

    assert_eq!(note_of_any(&patch.inbox[&late_id]), Some("superseded"));
}

/// Review minor 6: while a resumed Run waits for its Board commit, neither a result nor a
/// doc connects a repository: that commit does.
#[test]
fn nothing_connects_before_a_resumed_runs_board_commit() {
    let (mut state, inbox) = resumed_past_gate();
    state.repos.clear();

    let applied = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled));
    assert!(
        applied.is_none_or(|patch| reads(&patch.work).is_empty()),
        "a result before the Board commit connects nothing"
    );
    // "Set up" before that commit connects the repository `unset`, with no read: the
    // Board commit reads it.
    let (doc_id, doc) = setup_doc("acme/demo", &json!({}));
    let mut docs = inbox.clone();
    docs.insert(doc_id.clone(), doc.clone());
    let taking = in_context(&now(), &[], |ctx| {
        take(&state, &docs, &doc_id, &doc, ctx, BoardCommit::Awaited)
    });
    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}");
    };
    assert_eq!(patch.inbox[&doc_id].done_at(), Some(&now()));
    assert!(reads(&patch.work).is_empty(), "{:?}", patch.work);
    assert_eq!(
        setup_state(patch.state.as_ref().unwrap()),
        SetupState::Unset
    );
}

/// [`past_gate_with`] `reading`, its live batch's board read with the Status options `options`.
fn reading_with_options(options: &[&str]) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = past_gate_with(SetupState::Reading);
    let batch = state.workspace.last_mut().unwrap();
    batch.repos.insert("acme/demo".to_owned());
    batch.status_options = options.iter().map(|option| (*option).to_owned()).collect();
    (state, inbox)
}

/// Issue #30: a Setup read with no Board words proposes them from the Status options of the
/// batch's project, each word the option's own name, and the card shows them proposed.
#[test]
fn a_read_with_no_board_words_proposes_them_from_the_projects_options() {
    let (state, inbox) =
        reading_with_options(&["Todo", "In progress", "In review", "On hold", "Done"]);

    let next = apply_at(&state, &inbox, &read_of(Ok(proposal())))
        .unwrap()
        .state
        .unwrap();

    let proposal = next.repos[&demo()].proposal.clone().unwrap();
    let board = proposal.setup.board.unwrap();
    assert_eq!(
        (
            board.words.in_progress.as_str(),
            board.words.in_review.as_str(),
            board.words.hold.as_str(),
            board.words.done.as_str()
        ),
        ("In progress", "In review", "On hold", "Done")
    );
    assert_eq!(
        proposal.sources.get(&SetupRow::Board),
        Some(&SetupSource::Proposed)
    );
}

/// Issue #30: a project with none of the words proposes none; nor does a batch with no board.
#[test]
fn a_project_without_the_words_proposes_no_board() {
    for options in [&["Backlog", "Doing"][..], &[][..]] {
        let (state, inbox) = reading_with_options(options);

        let next = apply_at(&state, &inbox, &read_of(Ok(proposal())))
            .unwrap()
            .state
            .unwrap();

        assert_eq!(
            next.repos[&demo()].proposal.clone().unwrap().setup.board,
            None,
            "{options:?}"
        );
    }
}
