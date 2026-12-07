//! Review desk Task 6c: after Start, a review item of a repository with no confirmed Setup goes
//! through the clone on the Tie's machine, the Setup read, the setup card and the user's
//! confirm, in that order, before any quick read. Nothing of it runs before Start.

use super::review_start::{review_mut, review_row, searched};
use super::*;

use crate::domain::repo_setup::{SetupProposal, SetupState};
use crate::domain::review_connect::ConnectWait;
use crate::domain::rules::{clones_found, in_context_on};
use crate::domain::{AccountFit, CloneCandidate, Machine};

fn api() -> RepoName {
    RepoName::new("acme/api").unwrap()
}

fn machine(name: &str) -> Machine {
    Machine {
        name: HostName::new(name).unwrap(),
        agents_at_once: 1,
        up: true,
        ticked: true,
        account: AccountFit::Same,
        low: None,
    }
}

fn clone_on(repo: &str, host: &str) -> CloneCandidate {
    CloneCandidate {
        repo: RepoName::new(repo).unwrap(),
        folder: repo.split_once('/').unwrap().1.to_owned(),
        host: HostName::new(host).unwrap(),
    }
}

/// The machines every test below runs on: Laptop, then Desk, both ticked and up.
fn machines() -> Vec<Machine> {
    vec![machine("Laptop"), machine("Desk")]
}

/// `doc` (id `doc_id`) taken on `state`, the hosts holding `clones`.
fn taken_on(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (doc_id, doc): (&InboxId, &InboxDoc),
    clones: &[CloneCandidate],
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), doc.clone());
    let taking = in_context_on(&now(), clones, &machines(), |ctx| {
        take(state, &inbox, doc_id, doc, ctx, BoardCommit::Landed)
    });
    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}");
    };
    inbox.extend(patch.inbox.clone());
    (patch, inbox)
}

/// `outcome` applied to `state`, the hosts holding `clones`.
fn applied_on(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    outcome: WorkOutcome,
    clones: &[CloneCandidate],
) -> Patch {
    in_context_on(&now(), clones, &machines(), |ctx| {
        apply(state, inbox, &result(START, outcome), ctx)
    })
    .unwrap_or_default()
}

/// A Reviews batch whose search listed `rows` (its repositories confirmed when `connected`),
/// and its start card, asked on the hosts holding `clones`.
fn carded_on(
    rows: Vec<Row>,
    connected: bool,
    clones: &[CloneCandidate],
) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (_, state, inbox) = searched(rows, connected);
    let patch = applied_on(&state, &inbox, WorkOutcome::Settled, clones);
    assert!(patch.asked.contains(&qid("b1-1")), "{:?}", patch.asked);
    (patch.state.unwrap(), inbox)
}

/// Start on the card `b1-1` of `state`, the hosts holding `clones`.
fn started_on(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    clones: &[CloneCandidate],
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (_, doc) = answer_to(state, &qid("b1-1"), "Start");
    taken_on(
        state,
        inbox,
        (&id("1793534400300-answer-start"), &doc),
        clones,
    )
}

fn connect_of(state: &HudState, item: &str) -> Option<ConnectWait> {
    state.items[&item_id(item)]
        .requested_review
        .as_ref()
        .unwrap()
        .connect
        .clone()
}

fn clones_of(work: &[Work]) -> Vec<(&str, &str)> {
    work.iter()
        .filter_map(|work| match work {
            Work::CloneRepo { repo, host } => Some((repo.as_str(), host.as_str())),
            _ => None,
        })
        .collect()
}

fn reads_of(work: &[Work]) -> Vec<&str> {
    work.iter()
        .filter_map(|work| match work {
            Work::ReadSetup { repo } => Some(repo.as_str()),
            _ => None,
        })
        .collect()
}

/// The clone, the Setup read, the setup card and the confirm, in that order; each outcome
/// moves `connect` on, and Looks right clears it.
#[test]
fn start_clones_then_reads_the_setup_then_asks_the_setup_card() {
    let (state, inbox) = carded_on(vec![review_row("acme/api", 1)], false, &[]);

    let (patch, inbox) = started_on(&state, &inbox, &[]);
    assert_eq!(clones_of(&patch.work), [("acme/api", "Laptop")]);
    assert_eq!(
        reads_of(&patch.work),
        Vec::<&str>::new(),
        "no read before the clone"
    );
    let state = patch.state.unwrap();
    assert!(
        !state.repos.contains_key(&api()),
        "not connected before the clone"
    );
    assert_eq!(
        connect_of(&state, "acme-api-1"),
        Some(ConnectWait::Clone {
            machine: HostName::new("Laptop").unwrap()
        })
    );

    // The clone lands: the actor settles every task.
    let cloned = [clone_on("acme/api", "Laptop")];
    let patch = applied_on(&state, &inbox, WorkOutcome::Settled, &cloned);
    assert_eq!(reads_of(&patch.work), ["acme/api"]);
    assert_eq!(clones_of(&patch.work), Vec::<(&str, &str)>::new());
    let state = patch.state.unwrap();
    assert_eq!(state.repos[&api()].state, SetupState::Reading);
    assert_eq!(connect_of(&state, "acme-api-1"), Some(ConnectWait::Setup));

    let read = WorkOutcome::SetupRead {
        repo: api(),
        outcome: Ok(SetupProposal::default()),
    };
    let patch = applied_on(&state, &inbox, read, &cloned);
    assert_eq!(patch.asked, [qid("setup-acme--api")]);
    let state = patch.state.unwrap();
    assert_eq!(
        connect_of(&state, "acme-api-1"),
        Some(ConnectWait::SetupCard)
    );

    let (_, doc) = answer_to(&state, &qid("setup-acme--api"), "Looks right");
    let (patch, _) = taken_on(
        &state,
        &inbox,
        (&id("1793534400400-answer-setup"), &doc),
        &cloned,
    );
    let state = patch.state.unwrap();
    assert_eq!(state.repos[&api()].state, SetupState::Confirmed);
    assert_eq!(connect_of(&state, "acme-api-1"), None);
}

/// A repository with a confirmed Setup and a clone skips all of it.
#[test]
fn a_confirmed_setup_with_a_clone_needs_nothing() {
    let cloned = [clone_on("acme/api", "Laptop")];
    let (state, inbox) = carded_on(vec![review_row("acme/api", 1)], true, &cloned);

    let (patch, _) = started_on(&state, &inbox, &cloned);

    assert_eq!(clones_of(&patch.work), Vec::<(&str, &str)>::new());
    assert_eq!(reads_of(&patch.work), Vec::<&str>::new());
    let state = patch.state.unwrap();
    assert!(crate::domain::review_start::opened(
        &state.items[&item_id("acme-api-1")]
    ));
    assert_eq!(connect_of(&state, "acme-api-1"), None);
}

/// A confirmed Setup with no clone still waits for the clone first.
#[test]
fn a_confirmed_setup_with_no_clone_clones_first() {
    let (state, inbox) = carded_on(vec![review_row("acme/api", 1)], true, &[]);

    let (patch, _) = started_on(&state, &inbox, &[]);

    assert_eq!(clones_of(&patch.work), [("acme/api", "Laptop")]);
    assert_eq!(reads_of(&patch.work), Vec::<&str>::new());
}

/// The Tie `Order` of Desk clones on Desk, not on the first machine.
#[test]
fn the_clone_is_made_on_the_ties_machine() {
    let (state, mut inbox) = carded_on(vec![review_row("acme/api", 1)], false, &[]);
    let tie: InboxDoc = serde_json::from_value(json!({
        "kind": "repoSetup", "repo": "acme/api",
        "rows": {"machines": {"kind": "order", "machines": ["Desk"]}},
        "at": "2026-11-01T09:00:00.000Z", "doneAt": "2026-11-01T09:00:01.000Z", "note": null
    }))
    .unwrap();
    inbox.insert(id("1793534400000-repoSetup-t"), tie);

    let (patch, _) = started_on(&state, &inbox, &[]);

    assert_eq!(clones_of(&patch.work), [("acme/api", "Desk")]);
    assert_eq!(
        connect_of(patch.state.as_ref().unwrap(), "acme-api-1"),
        Some(ConnectWait::Clone {
            machine: HostName::new("Desk").unwrap()
        })
    );
}

/// Two items of one repository: one clone, one Setup read, one setup card.
#[test]
fn the_setup_card_asks_once_per_repository() {
    let rows = vec![review_row("acme/api", 1), review_row("acme/api", 2)];
    let (state, inbox) = carded_on(rows, false, &[]);
    let (patch, inbox) = started_on(&state, &inbox, &[]);
    assert_eq!(clones_of(&patch.work), [("acme/api", "Laptop")]);
    let state = patch.state.unwrap();

    // A settle while the clone runs asks the same one clone again, as a board Item's wait does:
    // the actor starts a clone once, and a restart still clones.
    let again = applied_on(&state, &inbox, WorkOutcome::Settled, &[]);
    assert_eq!(clones_of(&again.work), [("acme/api", "Laptop")]);

    let cloned = [clone_on("acme/api", "Laptop")];
    let patch = applied_on(&state, &inbox, WorkOutcome::Settled, &cloned);
    assert_eq!(reads_of(&patch.work), ["acme/api"]);
    let state = patch.state.unwrap();
    let read = WorkOutcome::SetupRead {
        repo: api(),
        outcome: Ok(SetupProposal::default()),
    };
    let patch = applied_on(&state, &inbox, read, &cloned);
    assert_eq!(patch.asked, [qid("setup-acme--api")]);
    let state = patch.state.unwrap();
    for item in ["acme-api-1", "acme-api-2"] {
        assert_eq!(
            connect_of(&state, item),
            Some(ConnectWait::SetupCard),
            "{item}"
        );
    }
    let later = applied_on(&state, &inbox, WorkOutcome::Settled, &cloned);
    assert_eq!(reads_of(&later.work), Vec::<&str>::new());
    assert!(later.asked.is_empty(), "{:?}", later.asked);
}

/// A clone a scan found reads no review item again through the issue path.
#[test]
fn no_classify_again_for_a_review_item() {
    let (state, inbox) = carded_on(vec![review_row("acme/api", 1)], false, &[]);
    let (patch, _) = started_on(&state, &inbox, &[]);
    let state = patch.state.unwrap();

    let found = clones_found(
        &state,
        BoardCommit::Landed,
        &[clone_on("acme/api", "Laptop")],
    );

    assert_eq!(found, Vec::<Work>::new());
}

/// An item whose head moved after Start is no longer opened: nothing connects for it.
#[test]
fn nothing_connects_for_an_item_whose_head_moved() {
    let (state, inbox) = carded_on(vec![review_row("acme/api", 1)], false, &[]);
    let (patch, inbox) = started_on(&state, &inbox, &[]);
    let mut state = patch.state.unwrap();
    review_mut(&mut state, "acme-api-1").head =
        "9e8d7c6b5a49382716059f8e7d6c5b4a39281706".to_owned();

    let patch = applied_on(
        &state,
        &inbox,
        WorkOutcome::Settled,
        &[clone_on("acme/api", "Laptop")],
    );

    assert_eq!(reads_of(&patch.work), Vec::<&str>::new());
    assert_eq!(clones_of(&patch.work), Vec::<(&str, &str)>::new());
    let state = patch.state.unwrap_or(state);
    assert!(!state.repos.contains_key(&api()));
    assert_eq!(connect_of(&state, "acme-api-1"), None);
}

/// A Board commit reads no Setup again for a repository whose only item's head moved after
/// Start: its read in flight died with the engine, and no token goes out before a new Start.
#[test]
fn the_board_reads_no_setup_again_for_an_item_no_longer_opened() {
    let (state, inbox) = carded_on(vec![review_row("acme/api", 1)], false, &[]);
    let cloned = [clone_on("acme/api", "Laptop")];
    let (patch, inbox) = started_on(&state, &inbox, &cloned);
    assert_eq!(reads_of(&patch.work), ["acme/api"]);
    let mut state = patch.state.unwrap();
    review_mut(&mut state, "acme-api-1").head =
        "9e8d7c6b5a49382716059f8e7d6c5b4a39281706".to_owned();

    let at_board =
        crate::domain::setup_card::connected(&state, &inbox, Patch::default(), &now(), true);

    assert_eq!(reads_of(&at_board.work), Vec::<&str>::new());
}
