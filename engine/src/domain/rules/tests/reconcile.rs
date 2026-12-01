use super::*;

// Task 14: reconcile at start (D7) and adoption by a new Run (I12).

/// I12: a new Run's board step adopts the live row it found under acme-demo-15's clone:
/// the Item carries it as its Worker, and is neither rated nor dispatched.
#[test]
fn a_new_runs_board_adopts_a_live_row_under_the_items_clone() {
    let (state, inbox) = begin(&HudState::default(), START);
    let WorkOutcome::Board(read) = board(vec![row("acme/demo", 15), row("acme/demo", 16)]) else {
        unreachable!("board() is a Board");
    };
    let rows = crate::domain::agents::parse_rows(
        &json!([{"id": "fake-live", "sessionId": "fake-live-session", "name": "gh-15",
            "cwd": "/code/demo/.claude/worktrees/gh-15", "kind": "background",
            "status": "busy", "state": "working"}])
        .to_string(),
    )
    .unwrap()
    .rows;
    let adopted =
        crate::domain::agents::adopted(&rows, "gh-15", Path::new("/code/demo"), &local(), None)
            .unwrap();
    assert!(
        crate::domain::agents::adopted(&rows, "gh-15", Path::new("/code/api"), &local(), None)
            .is_none(),
        "not under another clone"
    );
    let read = WorkOutcome::Board(BoardRead {
        adopted: BTreeMap::from([(item_id("acme-demo-15"), adopted)]),
        ..read
    });

    let patch = apply_at(&state, &inbox, &result(START, read)).unwrap();

    let rated: Vec<&str> = patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Rate { item, .. } => Some(item.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(rated, ["acme-demo-16"], "the adopted Item is not rated");
    let next = patch.state.unwrap();
    let worker = worker_of(&next, "acme-demo-15");
    assert_eq!(
        (
            worker.state,
            worker.id.as_deref(),
            worker.session_id.as_deref()
        ),
        (
            WorkerState::Working,
            Some("fake-live"),
            Some("fake-live-session")
        )
    );
    assert_eq!(worker.host, Some(local()));
    assert!(
        next.items[&item_id("acme-demo-15")]
            .history
            .values()
            .any(|line| line == "worker gh-15 adopted")
    );
}

/// Issue #7: a reconcile checks the dev server of the Part a Worker in its QA serves, as it
/// checks the whole repository's: the Part's server is gone with the old helper too.
#[test]
fn a_reconcile_checks_the_parts_server_of_a_worker_in_its_qa() {
    let (state, inbox) = running();
    let mut state = with_rows(
        &state,
        json!({"parts": [{"path": "packages/ui", "checks": [],
            "devServer": {"command": "node server.mjs", "port": 6006, "workerPorts": 6106}}]}),
    );
    let item = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    item.add_line(&now(), "ready at 3f9a2c1".to_owned());
    item.add_line(&now(), "qa-serve sent at 3f9a2c1".to_owned());
    item.changed_paths = Some(crate::domain::item::ChangedPaths {
        sha: "3f9a2c1".to_owned(),
        paths: vec!["packages/ui/Button.tsx".to_owned()],
    });
    let reconcile = result(
        START,
        WorkOutcome::Reconciled {
            host: local(),
            rows: Vec::new(),
            clones: BTreeMap::from([(
                RepoName::new("acme/demo").unwrap(),
                PathBuf::from("/code/demo"),
            )]),
            again: false,
        },
    );

    let patch = apply_at(&state, &inbox, &reconcile).unwrap();

    assert!(
        patch.work.contains(&Work::Serve {
            repo: RepoName::new("acme/demo").unwrap(),
            host: Some(crate::domain::HostName::new("local").unwrap()),
            parts: vec!["packages/ui".to_owned()],
        }),
        "{:?}",
        patch.work
    );
}

/// A resumed Run's reconcile: the newer live row of acme-demo-15's Worker is adopted, and
/// each Worker on the host has its tail read now.
#[test]
fn a_reconcile_adopts_a_newer_live_row_and_reads_every_tail() {
    let (state, inbox) = running();
    let rows = crate::domain::agents::parse_rows(
        &json!([
            {"id": "fake-acme-demo-15", "sessionId": "session-acme-demo-15", "name": "gh-15",
             "cwd": "/code/demo", "kind": "background", "startedAt": 1_000,
             "status": null, "state": "stopped"},
            {"id": "fake-copy", "sessionId": "session-copy", "name": "gh-15",
             "cwd": "/code/demo/.claude/worktrees/gh-15", "kind": "background",
             "startedAt": 2_000, "status": "busy", "state": "working"},
            {"id": "fake-stranger", "sessionId": "session-stranger", "name": "gh-99",
             "cwd": "/code/demo", "kind": "background", "status": "busy", "state": "working"}
        ])
        .to_string(),
    )
    .unwrap()
    .rows;
    let reconcile = result(
        START,
        WorkOutcome::Reconciled {
            host: local(),
            rows,
            clones: BTreeMap::from([(
                RepoName::new("acme/demo").unwrap(),
                PathBuf::from("/code/demo"),
            )]),
            again: false,
        },
    );

    let patch = apply_at(&state, &inbox, &reconcile).unwrap();

    // The dev server's check of the Worker's repository first (Task 15), then the tail.
    assert_eq!(
        patch.work,
        vec![
            Work::Serve {
                repo: RepoName::new("acme/demo").unwrap(),
                // The machine its Worker runs on (P3 Task 7).
                host: Some(crate::domain::HostName::new("local").unwrap()),
                parts: Vec::new(),
            },
            Work::Tail {
                item: item_id("acme-demo-15")
            }
        ]
    );
    let next = patch.state.unwrap();
    let worker = worker_of(&next, "acme-demo-15");
    assert_eq!(
        (worker.id.as_deref(), worker.session_id.as_deref()),
        (Some("fake-copy"), Some("session-copy"))
    );
    // Another host's reconcile names no Worker here.
    let elsewhere = result(
        START,
        WorkOutcome::Reconciled {
            host: HostName::new("wsl").unwrap(),
            rows: Vec::new(),
            clones: BTreeMap::new(),
            again: false,
        },
    );
    assert_eq!(apply_at(&state, &inbox, &elsewhere), None);
}

/// The rows of acme-demo-15's Worker name under its clone on a reconnect: its stored row gone
/// from the list, and one live row of the name that started at `started_at`.
fn reconnect_rows(started_at: u64) -> Vec<AgentRow> {
    crate::domain::agents::parse_rows(
        &json!([{"id": "fake-other", "sessionId": "session-other", "name": "gh-15",
            "cwd": "/code/demo/.claude/worktrees/gh-15", "kind": "background",
            "startedAt": started_at, "status": "busy", "state": "working"}])
        .to_string(),
    )
    .unwrap()
    .rows
}

/// The reconcile of the local host's rows `rows`, `again` on a new connection or a Run's first.
fn reconcile_of(rows: Vec<AgentRow>, again: bool) -> WorkResult {
    result(
        START,
        WorkOutcome::Reconciled {
            host: local(),
            rows,
            clones: BTreeMap::from([(
                RepoName::new("acme/demo").unwrap(),
                PathBuf::from("/code/demo"),
            )]),
            again,
        },
    )
}

/// The Worker id of acme-demo-15 after `patch` on `state` (a patch that adopts nothing may
/// change no state), and whether an "adopted" line was written.
fn adopted_by(state: &HudState, patch: &Patch) -> (Option<String>, bool) {
    let next = patch.state.as_ref().unwrap_or(state);
    let worker = worker_of(next, "acme-demo-15");
    let line = next.items[&item_id("acme-demo-15")]
        .history
        .values()
        .any(|line| line.starts_with("adopted "));
    (worker.id.clone(), line)
}

/// Remote Part A Task 8: a mid-Run reconcile (a host lost and back) with the stored row gone
/// adopts no older row of the Worker's name: only one that started since the Run began, less
/// the clock skew. A Run's first reconcile keeps its rule and adopts it.
#[test]
fn a_reconnect_with_the_stored_row_gone_adopts_no_older_row_of_the_name() {
    let (state, inbox) = running();
    let began = state.workspace.last().unwrap().began_at;
    let older = began - crate::domain::agents::CLOCK_SKEW - 1;

    let again = apply_at(&state, &inbox, &reconcile_of(reconnect_rows(older), true)).unwrap();
    let first = apply_at(&state, &inbox, &reconcile_of(reconnect_rows(older), false)).unwrap();

    assert_eq!(
        adopted_by(&state, &again),
        (Some("fake-acme-demo-15".to_owned()), false),
        "a reconnect adopts no row older than the batch"
    );
    assert_eq!(
        adopted_by(&state, &first),
        (Some("fake-other".to_owned()), true),
        "a first reconcile keeps its rule"
    );
}

/// The same reconnect adopts a row of the name that started since the Run began: a resume the
/// lost link cut.
#[test]
fn a_reconnect_with_the_stored_row_gone_adopts_a_row_started_in_the_run() {
    let (state, inbox) = running();
    let began = state.workspace.last().unwrap().began_at;

    let again = apply_at(
        &state,
        &inbox,
        &reconcile_of(reconnect_rows(began + 1_000), true),
    )
    .unwrap();

    assert_eq!(
        adopted_by(&state, &again),
        (Some("fake-other".to_owned()), true)
    );
}

/// Task 15: a dev server that did not start takes the start in flight back and holds the
/// repository's Items with the reason (the actor wrote `down` first); `Ok` commits
/// nothing of its own, and with `down` cleared the dispatch starts them again.
#[test]
fn a_dev_server_that_did_not_start_holds_the_repositorys_items_with_the_reason() {
    let (state, inbox) = dispatched_state();
    assert!(worker_of(&state, "acme-demo-15").id.is_none(), "in flight");
    let reason = "exited 1: \"Error: Cannot find module server.mjs\"";
    let down = crate::domain::dispatch::PortFacts {
        down: BTreeMap::from([(RepoName::new("acme/demo").unwrap(), reason.to_owned())]),
        ..crate::domain::dispatch::PortFacts::default()
    };
    let failed = result(
        START,
        WorkOutcome::DevServer {
            repo: RepoName::new("acme/demo").unwrap(),
            outcome: Err(reason.to_owned()),
        },
    );
    let patch = super::in_context_full(&now(), &[], false, &down, |ctx| {
        apply(&state, &inbox, &failed, ctx)
    })
    .unwrap();
    assert_eq!(dispatches(&patch), Vec::<&str>::new());
    let next = patch.state.unwrap();
    let line = format!("dev server did not start: {reason}");
    let held = format!("{line}; `retry` tries again");
    for id in ["acme-demo-15", "acme-demo-16"] {
        let item = &next.items[&item_id(id)];
        assert_eq!(item.worker, None, "{id}");
        assert_eq!(item.next.as_deref(), Some(held.as_str()), "{id}");
        assert_eq!(
            item.history.values().filter(|l| **l == line).count(),
            1,
            "{id}"
        );
    }
    // A second failure writes no second line.
    let again = super::in_context_full(&now(), &[], false, &down, |ctx| {
        apply(&next, &inbox, &failed, ctx)
    });
    assert_eq!(again, None);
    let up = result(
        START,
        WorkOutcome::DevServer {
            repo: RepoName::new("acme/demo").unwrap(),
            outcome: Ok(4100),
        },
    );
    let patch = apply_at(&next, &inbox, &up).unwrap();
    assert_eq!(dispatches(&patch), ["acme-demo-15", "acme-demo-16"]);
}

/// Ruling P5-R53: a reconcile never adopts for a Worker whose resume is pending. A newer live
/// row of its name is a copy its pending resume did not make on that resume's first hand-out
/// (an earlier order's, left by an engine that died), so adopting it here would drop the
/// resume's text and docs. The Worker keeps its id and its `pending`, with no "adopted" line,
/// and its tail is still read: the resume's own executor decides.
#[test]
fn a_reconcile_leaves_a_worker_with_a_pending_resume_to_that_resume() {
    let (mut state, inbox) = running();
    let pending = PendingWork::Resume {
        stop: None,
        session_id: "session-acme-demo-15".to_owned(),
        text: "The blockers are closed: continue your work on this branch.".to_owned(),
        since: Some(state.workspace.last().unwrap().began_at),
        rule: None,
        docs: Vec::new(),
    };
    let worker = state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.pending = Some(pending.clone());
    let began = state.workspace.last().unwrap().began_at;

    let patch = apply_at(&state, &inbox, &reconcile_of(reconnect_rows(began), false)).unwrap();

    assert_eq!(
        adopted_by(&state, &patch),
        (Some("fake-acme-demo-15".to_owned()), false)
    );
    let next = patch.state.as_ref().unwrap_or(&state);
    assert_eq!(worker_of(next, "acme-demo-15").pending, Some(pending));
    assert!(patch.work.contains(&Work::Tail {
        item: item_id("acme-demo-15")
    }));
}
