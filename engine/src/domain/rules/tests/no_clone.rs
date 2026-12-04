//! An Item whose repository no machine holds (P5-R38): the board read makes it `todo`, waiting
//! for its clone, which the Tie `All` makes; an old store's Item `blocked` for no local clone is
//! read again by a `retry`. A clone found makes the live Run read either again (`clones_found`: a
//! host's new scan, the Board commit's landing; a `retry`), as a probe's change on it would.

use super::*;
use crate::domain::CloneCandidate;
use crate::domain::rules::{clones_found, in_context_guarded};

/// The board's row of acme/api#5 `blocked` for no local clone, as the start step reads it.
fn no_clone_row() -> Row {
    let mut row = row("acme/api", 5);
    row.class = Class::Blocked;
    row.why = Some("no local clone".to_owned());
    row
}

/// A Run on the board of acme/demo#15 (`todo`) and acme/api#5 (`blocked`, no local clone).
fn without_a_clone() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    on_board(vec![row("acme/demo", 15), no_clone_row()])
}

fn clone_of(repo: &str, folder: &str) -> CloneCandidate {
    CloneCandidate {
        repo: RepoName::new(repo).unwrap(),
        folder: folder.to_owned(),
        host: crate::domain::HostName::new("local").unwrap(),
    }
}

/// acme/api#5 read again.
fn read_again() -> Work {
    Work::ClassifyAgain {
        item: item_id("acme-api-5"),
        key: issue_key("acme/api", 5),
    }
}

/// The patch a `retry` of acme-api-5 is taken with, the hosts holding `clones`.
fn retried(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    clones: &[CloneCandidate],
    guarded: bool,
) -> (InboxId, Patch) {
    let (doc_id, retry) = command("retry", Some("acme-api-5"));
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), retry.clone());
    let taking = in_context_guarded(&now(), clones, guarded, |ctx| {
        take(state, &inbox, &doc_id, &retry, ctx, BoardCommit::Landed)
    });
    match taking {
        Some(Taking::Taken(patch)) => (doc_id, patch),
        other => panic!("{other:?}"),
    }
}

/// The board's row of acme/api#5 that no machine holds a clone of, as the start step reads it
/// now (P5-R38): `todo`, waiting for its clone.
fn waiting_row() -> Row {
    let mut row = row("acme/api", 5);
    row.why = Some(crate::domain::dispatch::WAITS_FOR_A_CLONE.to_owned());
    row
}

/// Laptop, ticked, `up` or down.
fn laptop(up: bool) -> crate::domain::Machine {
    crate::domain::Machine {
        name: crate::domain::HostName::new("Laptop").unwrap(),
        agents_at_once: 1,
        up,
        ticked: true,
        account: crate::domain::AccountFit::Same,
        low: None,
    }
}

/// The Board commit of `rows` on `machines`, the hosts holding `clones`.
fn board_on(
    rows: Vec<Row>,
    machines: &[crate::domain::Machine],
    clones: &[CloneCandidate],
) -> Patch {
    let (state, inbox) = begin(&HudState::default(), START);
    crate::domain::rules::in_context_on(&now(), clones, machines, |ctx| {
        apply(&state, &inbox, &result(START, board(rows)), ctx)
    })
    .unwrap()
}

/// P5-R38 (P5-R33's Board-commit path): an Item of a repository no machine holds is `todo`,
/// waiting for its clone as the dispatch's Items do ("waits for its clone on Laptop", HELD ·
/// CLONING), and the Tie `All` clones it on the first ticked machine that is up. It is not
/// rated (a rating needs the clone) and its Setup is not read before the clone lands.
#[test]
fn an_item_no_machine_holds_waits_for_its_clone_and_all_clones_it() {
    let patch = board_on(
        vec![row("acme/demo", 15), waiting_row()],
        &[laptop(true)],
        &[clone_of("acme/demo", "demo")],
    );

    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-api-5")];
    assert_eq!(item.class, Class::Todo);
    assert_eq!(item.next.as_deref(), Some("waits for its clone on Laptop"));
    assert!(
        patch.work.contains(&Work::CloneRepo {
            repo: RepoName::new("acme/api").unwrap(),
            host: crate::domain::HostName::new("Laptop").unwrap(),
        }),
        "{:?}",
        patch.work
    );
    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Rate { item, .. } if *item == item_id("acme-api-5"))),
        "{:?}",
        patch.work
    );
    assert!(
        !patch.work.contains(&Work::ReadSetup {
            repo: RepoName::new("acme/api").unwrap()
        }),
        "{:?}",
        patch.work
    );
    assert!(
        !next.items[&item_id("acme-api-5")]
            .next
            .as_deref()
            .unwrap()
            .contains("Settings, Hosts")
    );
}

/// With no ticked machine up, nothing is cloned: the Item says no machine of the repository is
/// up, and waits.
#[test]
fn an_item_no_machine_holds_with_no_machine_up_clones_nothing() {
    let patch = board_on(vec![waiting_row()], &[laptop(false)], &[]);

    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id("acme-api-5")].next.as_deref(),
        // Re-review 2 M1: the clone wait's own line, not the Order's "no machine … is up".
        Some("waits for its clone: no machine of this repository is up")
    );
    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::CloneRepo { .. })),
        "{:?}",
        patch.work
    );
}

/// The clone lands: the scan that finds it reads the waiting Item again, as for an old store's
/// Item blocked for no clone.
#[test]
fn a_clone_found_reads_the_item_that_waited_for_it_again() {
    let state = board_on(vec![waiting_row()], &[laptop(true)], &[])
        .state
        .unwrap();

    assert_eq!(
        clones_found(&state, BoardCommit::Landed, &[clone_of("acme/api", "api")]),
        vec![read_again()]
    );
}

#[test]
fn an_old_stores_item_blocked_for_no_clone_shows_the_new_hint() {
    let (state, _) = without_a_clone();

    let item = &state.items[&item_id("acme-api-5")];
    assert_eq!(item.class, Class::Blocked);
    let next = item.next.as_deref().unwrap();
    assert!(next.starts_with(crate::domain::NO_CLONE_HINT), "{next}");
    assert!(!next.contains("Settings, Hosts"), "{next}");
}

/// A scan that finds the repository's clone reads its blocked Item again, and only that one.
#[test]
fn a_clone_found_reads_the_item_blocked_for_it_again() {
    let (state, _) = without_a_clone();
    let clones = [clone_of("acme/demo", "demo"), clone_of("acme/api", "api")];

    assert_eq!(
        clones_found(&state, BoardCommit::Landed, &clones),
        vec![read_again()]
    );
}

/// No clone of its repository yet (a near miss is none), no live Run, or a Run that awaits its
/// Board commit (that commit reads them): nothing is read again.
#[test]
fn no_clone_of_its_repository_or_no_run_reads_nothing() {
    let (state, _) = without_a_clone();
    let near = [clone_of("acme/demo", "demo"), clone_of("globex/api", "api")];
    let clones = [clone_of("acme/api", "api")];
    let mut stopped = state.clone();
    stopped.workspace.last_mut().unwrap().state = BatchState::Closed;
    let mut booting = state.clone();
    booting.workspace.last_mut().unwrap().state = BatchState::Booting;

    assert_eq!(clones_found(&state, BoardCommit::Landed, &near), vec![]);
    assert_eq!(clones_found(&stopped, BoardCommit::Landed, &clones), vec![]);
    assert_eq!(
        clones_found(&booting, BoardCommit::Awaited, &clones),
        vec![]
    );
    assert_eq!(
        clones_found(&HudState::default(), BoardCommit::Landed, &clones),
        vec![]
    );
}

/// An Item blocked for another reason is not read again for a clone.
#[test]
fn an_item_blocked_for_another_reason_is_not_read_again() {
    let mut other = row("acme/api", 5);
    other.class = Class::Blocked;
    other.why = Some("In Review without an open PR that closes it".to_owned());
    let (state, _) = on_board(vec![other]);

    assert_eq!(
        clones_found(&state, BoardCommit::Landed, &[clone_of("acme/api", "api")]),
        vec![]
    );
}

/// A Board commit that lands after a scan found the clone (the scan came while the board was
/// read, so no rule could read the Item then) reads it again at once.
#[test]
fn a_board_commit_reads_again_an_item_whose_clone_a_scan_found_meanwhile() {
    let (state, inbox) = begin(&HudState::default(), START);
    let clones = [clone_of("acme/api", "api")];

    let patch = in_context(&now(), &clones, |ctx| {
        apply(
            &state,
            &inbox,
            &result(START, board(vec![row("acme/demo", 15), no_clone_row()])),
            ctx,
        )
    })
    .unwrap();

    assert!(patch.work.contains(&read_again()), "{:?}", patch.work);
}

/// The read again comes back as a probe's change: its row `todo` now, the Item is `todo` and
/// rated, as an Item a board change brings in.
#[test]
fn a_change_that_reads_a_clone_found_makes_the_item_todo_and_rates_it() {
    let (state, inbox) = without_a_clone();
    // The poll names no Item only a read again added (`poll::read_again`): the row alone.
    let patch = changed(
        &state,
        &inbox,
        change(vec![row("acme/demo", 15), row("acme/api", 5)]),
    );

    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id("acme-api-5")].class, Class::Todo);
    assert!(
        patch.work.iter().any(|work| matches!(
            work,
            Work::Rate { item, .. } if *item == item_id("acme-api-5")
        )),
        "{:?}",
        patch.work
    );
}

/// `retry` with a clone found: the Item is read again, taken with no note, the line says why.
#[test]
fn retry_reads_the_item_again_once_a_clone_is_found() {
    let (state, inbox) = without_a_clone();

    let (doc_id, patch) = retried(&state, &inbox, &[clone_of("acme/api", "api")], false);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(patch.work, vec![read_again()]);
    let item = &patch.state.unwrap().items[&item_id("acme-api-5")];
    assert!(
        item.history
            .values()
            .any(|line| line == "retried from the HUD: a clone of acme/api is found, read again"),
        "{:?}",
        item.history
    );
}

/// A read again that keeps failing leaves the Item blocked: each `retry` reads it again, but
/// its line is written once in the Run.
#[test]
fn retry_again_writes_its_line_once() {
    let (state, inbox) = without_a_clone();
    let clones = [clone_of("acme/api", "api")];
    let (_, first) = retried(&state, &inbox, &clones, false);

    let (_, second) = retried(&first.state.unwrap(), &inbox, &clones, false);

    assert_eq!(second.work, vec![read_again()]);
    let item = &second.state.unwrap().items[&item_id("acme-api-5")];
    assert_eq!(
        item.history
            .values()
            .filter(|line| *line == "retried from the HUD: a clone of acme/api is found, read again")
            .count(),
        1
    );
}

/// The read is a read: under the write guard it goes as without it.
#[test]
fn retry_under_the_write_guard_reads_the_item_again_too() {
    let (state, inbox) = without_a_clone();

    let (_, patch) = retried(&state, &inbox, &[clone_of("acme/api", "api")], true);

    assert_eq!(patch.work, vec![read_again()]);
}

/// P5-R38: `retry` with still no clone reads the Item again too: it then waits for its clone,
/// which the Tie `All` makes.
#[test]
fn retry_with_still_no_clone_reads_the_item_again() {
    let (state, inbox) = without_a_clone();

    let (doc_id, patch) = retried(&state, &inbox, &[clone_of("acme/demo", "demo")], false);
    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(patch.work, vec![read_again()]);
}

/// A request-born Item is no scope Item: no probe reads it, so a clone found reads it not again.
#[test]
fn a_request_item_blocked_for_no_clone_is_not_read_again() {
    let (mut state, _) = without_a_clone();
    state.items.get_mut(&item_id("acme-api-5")).unwrap().source = "hud".to_owned();

    assert_eq!(
        clones_found(&state, BoardCommit::Landed, &[clone_of("acme/api", "api")]),
        vec![]
    );
}
