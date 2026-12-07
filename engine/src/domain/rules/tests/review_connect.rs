//! Review desk Task 6c: after Start, a review item of a repository with no confirmed Setup goes
//! through the clone on the Tie's machine, the Setup read, the setup card and the user's
//! confirm, in that order, before any quick read. Nothing of it runs before Start.

use super::review_start::{review_mut, review_row, searched};
use super::*;

use crate::domain::dispatch::{FailedClone, PortFacts};
use crate::domain::repo_setup::{SetupProposal, SetupState};
use crate::domain::review_connect::ConnectWait;
use crate::domain::rules::{clones_found, in_context_on};
use crate::domain::{AccountFit, CloneCandidate, Machine};

pub(super) fn api() -> RepoName {
    RepoName::new("acme/api").unwrap()
}

pub(super) fn machine(name: &str) -> Machine {
    Machine {
        name: HostName::new(name).unwrap(),
        agents_at_once: 1,
        up: true,
        ticked: true,
        account: AccountFit::Same,
        low: None,
    }
}

pub(super) fn clone_on(repo: &str, host: &str) -> CloneCandidate {
    CloneCandidate {
        repo: RepoName::new(repo).unwrap(),
        folder: repo.split_once('/').unwrap().1.to_owned(),
        host: HostName::new(host).unwrap(),
    }
}

/// The machines every test below runs on: Laptop, then Desk, both ticked and up.
pub(super) fn machines() -> Vec<Machine> {
    vec![machine("Laptop"), machine("Desk")]
}

/// `doc` (id `doc_id`) taken on `state`, the hosts holding `clones`.
pub(super) fn taken_on(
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
pub(super) fn applied_on(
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
pub(super) fn carded_on(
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
pub(super) fn started_on(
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

fn next_of<'a>(state: &'a HudState, item: &str) -> Option<&'a str> {
    state.items[&item_id(item)].next.as_deref()
}

/// `outcome` applied to `state` on [`machines`], acme/api's clone on Laptop failed for
/// `reason`.
fn applied_failing(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    outcome: WorkOutcome,
    reason: &str,
) -> Patch {
    let failed = [FailedClone {
        repo: api(),
        host: HostName::new("Laptop").unwrap(),
        reason: reason.to_owned(),
    }];
    let machines = machines();
    let ctx = WorkContext {
        wake: Wake { now: &now() },
        clones: &[],
        write_guard: false,
        ports: &PortFacts::default(),
        windows: None,
        workspace: None,
        machines: &machines,
        failed_clones: &failed,
        idle_sessions: &[],
    };
    apply(state, inbox, &result(START, outcome), &ctx).unwrap_or_default()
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
    // Connected unread, as a board Item's repository is: Try again and the Tie reach it.
    assert_eq!(state.repos[&api()].state, SetupState::Unset);
    assert_eq!(state.repos[&api()].failed, None);
    assert_eq!(
        connect_of(&state, "acme-api-1"),
        Some(ConnectWait::Clone {
            machine: HostName::new("Laptop").unwrap()
        })
    );
    assert_eq!(
        next_of(&state, "acme-api-1"),
        Some("waits for its clone on Laptop")
    );

    // The clone lands: the actor settles every task.
    let cloned = [clone_on("acme/api", "Laptop")];
    let patch = applied_on(&state, &inbox, WorkOutcome::Settled, &cloned);
    assert_eq!(reads_of(&patch.work), ["acme/api"]);
    assert_eq!(clones_of(&patch.work), Vec::<(&str, &str)>::new());
    let state = patch.state.unwrap();
    assert_eq!(state.repos[&api()].state, SetupState::Reading);
    assert_eq!(connect_of(&state, "acme-api-1"), Some(ConnectWait::Setup));
    assert_eq!(next_of(&state, "acme-api-1"), None, "the clone's line goes");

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

/// A confirmed Setup and a clone clear a wait the item held: a confirm made in Settings while
/// the card waited.
#[test]
fn a_confirm_in_settings_clears_the_card_wait() {
    let cloned = [clone_on("acme/api", "Laptop")];
    let (state, inbox) = carded_on(vec![review_row("acme/api", 1)], true, &cloned);
    let (patch, inbox) = started_on(&state, &inbox, &cloned);
    let mut state = patch.state.unwrap();
    review_mut(&mut state, "acme-api-1").connect = Some(ConnectWait::SetupCard);

    let patch = applied_on(&state, &inbox, WorkOutcome::Settled, &cloned);

    assert_eq!(connect_of(&patch.state.unwrap(), "acme-api-1"), None);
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

/// A clone a scan found reads no review item again through the issue path: the settle after
/// it reads the Setup, and nothing classifies the item.
#[test]
fn no_classify_again_for_a_review_item() {
    let (state, inbox) = carded_on(vec![review_row("acme/api", 1)], false, &[]);
    let (patch, inbox) = started_on(&state, &inbox, &[]);
    let state = patch.state.unwrap();
    let cloned = [clone_on("acme/api", "Laptop")];

    let found = clones_found(&state, BoardCommit::Landed, &cloned);
    let settled = applied_on(&state, &inbox, WorkOutcome::Settled, &cloned);

    assert_eq!(found, Vec::<Work>::new());
    assert_eq!(reads_of(&settled.work), ["acme/api"]);
    assert!(
        !settled
            .work
            .iter()
            .any(|work| matches!(work, Work::ClassifyAgain { .. })),
        "{:?}",
        settled.work
    );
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
    assert_eq!(
        state.repos[&api()].state,
        SetupState::Unset,
        "connected at Start, never read"
    );
    assert_eq!(connect_of(&state, "acme-api-1"), None);
    assert!(
        !next_of(&state, "acme-api-1").is_some_and(crate::domain::dispatch::is_clone_line),
        "no clone line to ask the clone again: {:?}",
        next_of(&state, "acme-api-1")
    );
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

    let at_board = crate::domain::setup_card::connected(
        &state,
        &inbox,
        Patch::default(),
        (&now(), true),
        None,
    );

    assert_eq!(reads_of(&at_board.work), Vec::<&str>::new());
}

/// An opened item whose Tie names only a machine that is gone waits for a machine: `connect` is
/// not none (none reads as connected), and no clone or read goes out.
#[test]
fn an_item_whose_tied_machine_is_gone_waits_for_a_machine() {
    let (state, mut inbox) = carded_on(vec![review_row("acme/api", 1)], false, &[]);
    let tie: InboxDoc = serde_json::from_value(json!({
        "kind": "repoSetup", "repo": "acme/api",
        "rows": {"machines": {"kind": "order", "machines": ["Gone"]}},
        "at": "2026-11-01T09:00:00.000Z", "doneAt": "2026-11-01T09:00:01.000Z", "note": null
    }))
    .unwrap();
    inbox.insert(id("1793534400000-repoSetup-t"), tie);

    let (patch, _) = started_on(&state, &inbox, &[]);

    assert_eq!(clones_of(&patch.work), Vec::<(&str, &str)>::new());
    assert_eq!(reads_of(&patch.work), Vec::<&str>::new());
    let state = patch.state.unwrap();
    assert_eq!(connect_of(&state, "acme-api-1"), Some(ConnectWait::Machine));
    assert_eq!(
        next_of(&state, "acme-api-1"),
        Some("waits for its clone: no machine of this repository is up")
    );
}

/// A failed clone says why on the item and sends nothing; the repository is connected, so
/// Settings' Try again reaches it, and the clone that then lands reads the Setup.
#[test]
fn a_failed_clone_says_why_and_try_again_reads_the_setup() {
    let (state, inbox) = carded_on(vec![review_row("acme/api", 1)], false, &[]);
    let (patch, inbox) = started_on(&state, &inbox, &[]);
    let state = patch.state.unwrap();

    let failed = applied_failing(
        &state,
        &inbox,
        WorkOutcome::Settled,
        "fatal: repository not found",
    );

    assert_eq!(clones_of(&failed.work), Vec::<(&str, &str)>::new());
    let state = failed.state.unwrap_or(state);
    assert_eq!(
        next_of(&state, "acme-api-1"),
        Some("clone failed on Laptop: fatal: repository not found")
    );
    assert!(
        state.repos.contains_key(&api()),
        "Try again needs a connected repository"
    );

    // Try again cloned it: the actor's landing reads the Setup of the unread entry.
    let landed = crate::domain::setup_card::clone_landed(&state, &api(), true).unwrap();
    assert_eq!(reads_of(&landed.work), ["acme/api"]);
    let state = landed.state.unwrap();
    let settled = applied_on(
        &state,
        &inbox,
        WorkOutcome::Settled,
        &[clone_on("acme/api", "Laptop")],
    );
    let state = settled.state.unwrap();
    assert_eq!(connect_of(&state, "acme-api-1"), Some(ConnectWait::Setup));
    assert_eq!(next_of(&state, "acme-api-1"), None);
}

/// A Board commit reads the Setup of a repository an issue batch's Item needs, even when the
/// Reviews view holds only an unopened review item of it.
#[test]
fn another_batchs_item_of_the_repository_still_reads_it() {
    let (state, inbox) = carded_on(vec![review_row("acme/api", 1)], false, &[]);
    let (patch, inbox) = started_on(&state, &inbox, &[clone_on("acme/api", "Laptop")]);
    let mut view = patch.state.unwrap();
    assert_eq!(view.repos[&api()].state, SetupState::Reading);
    review_mut(&mut view, "acme-api-1").head =
        "9e8d7c6b5a49382716059f8e7d6c5b4a39281706".to_owned();
    let mut whole = view.clone();
    let mut issue = crate::domain::board::item_of(&row("acme/api", 5));
    issue.batch = Some(BatchId::new("b2").unwrap());
    whole.items.insert(item_id("acme-api-5"), issue);

    let at_board = crate::domain::setup_card::connected(
        &view,
        &inbox,
        Patch::default(),
        (&now(), true),
        Some(&whole),
    );

    assert_eq!(reads_of(&at_board.work), ["acme/api"]);
}

/// A Setup read that failed asks the card on the defaults: the item waits for its answer.
#[test]
fn a_failed_setup_read_waits_for_the_card() {
    let cloned = [clone_on("acme/api", "Laptop")];
    let (state, inbox) = carded_on(vec![review_row("acme/api", 1)], false, &cloned);
    let (patch, inbox) = started_on(&state, &inbox, &cloned);
    let state = patch.state.unwrap();

    let read = WorkOutcome::SetupRead {
        repo: api(),
        outcome: Err("no clone".to_owned()),
    };
    let patch = applied_on(&state, &inbox, read, &cloned);

    assert_eq!(patch.asked, [qid("setup-acme--api")]);
    assert_eq!(
        reads_of(&patch.work),
        Vec::<&str>::new(),
        "the card asks; no read again"
    );
    assert_eq!(
        connect_of(&patch.state.unwrap(), "acme-api-1"),
        Some(ConnectWait::SetupCard)
    );
}

/// A setup card a new batch dropped is asked again at the Board commit for an opened review
/// item's repository.
#[test]
fn a_dropped_setup_card_is_asked_again_at_the_board() {
    let cloned = [clone_on("acme/api", "Laptop")];
    let (state, inbox) = carded_on(vec![review_row("acme/api", 1)], false, &cloned);
    let (patch, inbox) = started_on(&state, &inbox, &cloned);
    let state = patch.state.unwrap();
    let read = WorkOutcome::SetupRead {
        repo: api(),
        outcome: Ok(SetupProposal::default()),
    };
    let mut state = applied_on(&state, &inbox, read, &cloned).state.unwrap();
    state.questions.remove(&qid("setup-acme--api"));

    let at_board = crate::domain::setup_card::connected(
        &state,
        &inbox,
        Patch::default(),
        (&now(), true),
        None,
    );

    assert_eq!(at_board.asked, [qid("setup-acme--api")]);
}

/// The Reviews batch's Close ends an item skipped: its connect step goes with it.
#[test]
fn the_reviews_batch_close_clears_the_connect_step() {
    let (state, inbox) = carded_on(vec![review_row("acme/api", 1)], false, &[]);
    let (patch, inbox) = started_on(&state, &inbox, &[]);
    let state = patch.state.unwrap();
    assert!(connect_of(&state, "acme-api-1").is_some());
    let close: InboxDoc = serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();

    let (patch, _) = taken_on(
        &state,
        &inbox,
        (&id("1793534400500-batch-settings-a"), &close),
        &[],
    );

    assert_eq!(connect_of(&patch.state.unwrap(), "acme-api-1"), None);
}
