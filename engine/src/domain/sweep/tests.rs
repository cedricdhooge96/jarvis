//! The sweep's compare, in the record's words (bounded resources, Task 13; Review Focus 1 to 3).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::json;

use super::*;
use crate::domain::flow_step::FlowStep;
use crate::domain::host::{HostConfig, HostKind, HostSettings};
use crate::domain::item::{Item, Worker, WorkerState};

/// 2026-11-01T00:00:00Z.
const THEN: u64 = 1_793_491_200_000;
const MINUTE: u64 = 60 * 1000;
const DAY: u64 = 24 * 60 * MINUTE;
const CLONE: &str = "/home/user/code/demo";

fn at(ms: u64) -> Timestamp {
    Timestamp::from_epoch_millis(i64::try_from(ms).unwrap())
}

fn host(name: &str) -> HostName {
    HostName::new(name).unwrap()
}

fn id(text: &str) -> ItemId {
    ItemId::new(text).unwrap()
}

fn repo(text: &str) -> RepoName {
    RepoName::new(text).unwrap()
}

/// The machines `this-computer` (local) and `build-box` (ssh).
fn hosts() -> HostList {
    let config = |name: &str, kind: HostKind| HostConfig {
        name: host(name),
        kind,
        settings: HostSettings::default(),
    };
    HostList::new(vec![
        config("this-computer", HostKind::Local),
        config(
            "build-box",
            HostKind::Ssh {
                alias: "build-box".to_owned(),
            },
        ),
    ])
    .unwrap()
}

/// Item #`n` of acme/demo in `class`, its newest line a day before `THEN`.
fn item(n: u32, class: &str) -> Item {
    let mut item = crate::domain::carry::examples::item("acme/demo", n, class);
    item.history
        .insert(THEN - DAY, "the newest line".to_owned());
    item
}

/// The record of `name` for Item `item` of `repo` on `host`, made at `made`.
fn record(
    item: &str,
    repo: &str,
    name: &str,
    host: Option<&str>,
    made: Option<u64>,
) -> SessionLogs {
    serde_json::from_value(json!({
        "item": item, "repo": repo, "name": name, "sessions": [],
        "host": host, "madeAt": made
    }))
    .unwrap()
}

/// The clone's own worktree and its `.claude/worktrees/<name>` ones, each `bytes` big.
fn worktrees(repo_name: &str, clone: &str, names: &[&str]) -> Vec<WorktreeSeen> {
    let main = WorktreeSeen {
        repo: repo(repo_name),
        clone: PathBuf::from(clone),
        path: PathBuf::from(clone),
        branch: Some("main".to_owned()),
        bytes: None,
    };
    std::iter::once(main)
        .chain(names.iter().map(|name| WorktreeSeen {
            repo: repo(repo_name),
            clone: PathBuf::from(clone),
            path: worktree_path(clone, name),
            branch: Some(format!("worktree-{name}")),
            bytes: Some(1_000_000),
        }))
        .collect()
}

fn worktree_path(clone: &str, name: &str) -> PathBuf {
    PathBuf::from(clone).join(".claude/worktrees").join(name)
}

/// `this-computer` answered with `reality` ([`answered`]); `build-box` is left out.
fn seen_here(reality: Reality) -> BTreeMap<Option<HostName>, Seen> {
    BTreeMap::from([(Some(host("this-computer")), answered(reality))])
}

/// A machine that answered with `reality`, its rows read and each clone its worktrees name.
fn answered(mut reality: Reality) -> Seen {
    reality.rows_read = true;
    let repos: Vec<RepoName> = reality
        .worktrees
        .iter()
        .map(|tree| tree.repo.clone())
        .collect();
    reality.repos_read.extend(repos);
    Seen::Known(reality)
}

/// The report of `host` in `report`, which must be known.
fn known<'a>(
    report: &'a SweepReport,
    name: &str,
) -> (&'a [Leftover], &'a [KeptWorktree], &'a [Unnamed], &'a InUse) {
    match &report.machines[&Some(host(name))] {
        MachineReport::Known {
            leftovers,
            kept,
            unnamed,
            live,
        } => (leftovers, kept, unnamed, live),
        MachineReport::Unknown => panic!("{name} is unknown"),
    }
}

/// A state with acme-demo-21 skipped (ended) and its record `gh-21` on this computer, made at
/// `made`, whose clean up never landed.
fn skipped_21(made: Option<u64>) -> HudState {
    let mut state = HudState::default();
    state.items.insert(id("acme-demo-21"), item(21, "skipped"));
    state.session_logs = vec![record(
        "acme-demo-21",
        "acme/demo",
        "gh-21",
        Some("this-computer"),
        made,
    )];
    state
}

/// Review Focus 1: a machine that does not answer is unknown, never absent: nothing on it is a
/// leftover, and its records stay as they are.
#[test]
fn an_unanswered_machine_is_unknown_never_absent() {
    let mut state = skipped_21(Some(THEN - DAY));
    state.session_logs[0].host = Some(host("build-box"));
    let before = state.clone();

    for seen in [
        seen_here(Reality::default()),
        BTreeMap::from([
            (Some(host("this-computer")), Seen::Known(Reality::default())),
            (Some(host("build-box")), Seen::Unknown),
        ]),
    ] {
        let report = compare(&state, &hosts(), &seen, &at(THEN));
        assert_eq!(
            report.machines[&Some(host("build-box"))],
            MachineReport::Unknown
        );
        let (leftovers, ..) = known(&report, "this-computer");
        assert!(leftovers.is_empty(), "the record is build-box's");
        assert_eq!(report.machines.len(), 2, "every machine is listed");
    }
    assert_eq!(state, before, "the compare changes no record");
}

/// Review Focus 2: a person's own `.claude/worktrees/gh-*` worktree that no record names is
/// listed as not in the record, never as a leftover; a record of another repository, or of a
/// name that is only a prefix of the folder's, does not name it.
#[test]
fn a_worktree_the_record_does_not_name_is_never_a_leftover() {
    let mut state = skipped_21(Some(THEN - DAY));
    // The ended Item's record is acme/api's gh-21; gh-2 is acme/demo's.
    state.session_logs[0].repo = repo("acme/api");
    state.items.insert(id("acme-demo-2"), item(2, "done"));
    state.session_logs.push(record(
        "acme-demo-2",
        "acme/demo",
        "gh-2",
        Some("this-computer"),
        Some(THEN - DAY),
    ));
    let reality = Reality {
        worktrees: worktrees("acme/demo", CLONE, &["gh-7", "gh-21"]),
        rows: vec![row("job-7", "gh-7", CLONE)],
        ..Reality::default()
    };

    let report = compare(&state, &hosts(), &seen_here(reality), &at(THEN));

    let (leftovers, _, unnamed, live) = known(&report, "this-computer");
    assert_eq!(leftovers.len(), 2, "both records are leftovers by record");
    assert!(
        leftovers
            .iter()
            .all(|left| left.worktree.is_none() && left.rows == Some(Vec::new())),
        "{leftovers:?}"
    );
    // No clone of acme/api was read: its worktree is unknown, never none.
    assert_eq!(
        leftovers
            .iter()
            .map(|left| (left.repo.as_str(), left.worktree_read))
            .collect::<Vec<_>>(),
        [("acme/api", false), ("acme/demo", true)]
    );
    assert_eq!(
        unnamed,
        [
            Unnamed::Worktree {
                path: worktree_path(CLONE, "gh-7"),
                bytes: Some(1_000_000),
            },
            Unnamed::Worktree {
                path: worktree_path(CLONE, "gh-21"),
                bytes: Some(1_000_000),
            },
            Unnamed::Row {
                id: "job-7".to_owned(),
                name: "gh-7".to_owned(),
                state: Some("working".to_owned()),
            },
        ]
    );
    assert_eq!(live.worktrees.len(), 0);
}

/// Review Focus 3: a start in flight (its worktree there, no session landed) is not a leftover
/// for ten minutes, even when its Item ended meanwhile: it is in use until then.
#[test]
fn a_start_younger_than_ten_minutes_is_left_alone() {
    let made = THEN;
    let state = skipped_21(Some(made));
    let reality = Reality {
        worktrees: worktrees("acme/demo", CLONE, &["gh-21"]),
        ..Reality::default()
    };
    let seen = seen_here(reality);

    let young = compare(&state, &hosts(), &seen, &at(made + 9 * MINUTE));
    let (leftovers, _, unnamed, live) = known(&young, "this-computer");
    assert_eq!(leftovers.len(), 0);
    assert!(unnamed.is_empty(), "the record names it");
    assert_eq!(live.worktrees.len(), 1);

    let old = compare(&state, &hosts(), &seen, &at(made + 10 * MINUTE));
    let (leftovers, _, _, live) = known(&old, "this-computer");
    assert_eq!(leftovers.len(), 1);
    assert_eq!(
        leftovers[0].worktree.as_ref().map(|tree| &tree.path),
        Some(&worktree_path(CLONE, "gh-21"))
    );
    assert_eq!(leftovers[0].ended_at, Some(THEN - DAY));
    assert_eq!(live.worktrees.len(), 0);

    // A record stored before its age was kept is from an earlier release: old enough.
    let ageless = compare(&skipped_21(None), &hosts(), &seen, &at(THEN));
    assert_eq!(known(&ageless, "this-computer").0.len(), 1);
}

/// Fix round 1 (I1): the record keeps its first making across a new start, so a record made a
/// day ago whose Item's newest start ended 5 minutes ago (a Retry that failed fast, then Leave
/// it blocked) is left alone: a late session may still be starting. Ten minutes after that
/// line it is a leftover.
#[test]
fn a_retry_that_ended_minutes_ago_is_left_alone_however_old_its_record() {
    let mut state = skipped_21(Some(THEN - DAY));
    if let Some(item) = state.items.get_mut(&id("acme-demo-21")) {
        item.history
            .insert(THEN - 5 * MINUTE, "left blocked".to_owned());
    }
    let seen = seen_here(Reality {
        worktrees: worktrees("acme/demo", CLONE, &["gh-21"]),
        ..Reality::default()
    });

    let soon = compare(&state, &hosts(), &seen, &at(THEN));
    let (leftovers, _, _, live) = known(&soon, "this-computer");
    assert_eq!(leftovers.len(), 0);
    assert_eq!(live.worktrees.len(), 1);

    let later = compare(&state, &hosts(), &seen, &at(THEN + 5 * MINUTE));
    assert_eq!(known(&later, "this-computer").0.len(), 1);
}

/// Fix round 1 (I4, Ruling R13): an Item in its clean up (which runs, or waits for its card's
/// answer) is in use, never a leftover, however old its end.
#[test]
fn an_item_in_its_clean_up_is_in_use_never_a_leftover() {
    let mut state = skipped_21(Some(THEN - DAY));
    if let Some(item) = state.items.get_mut(&id("acme-demo-21")) {
        item.step = Some(FlowStep::CleanUp);
    }
    let seen = seen_here(Reality {
        worktrees: worktrees("acme/demo", CLONE, &["gh-21"]),
        ..Reality::default()
    });

    let report = compare(&state, &hosts(), &seen, &at(THEN + DAY));

    let (leftovers, _, unnamed, live) = known(&report, "this-computer");
    assert_eq!(leftovers.len(), 0);
    assert_eq!(unnamed.len(), 0, "its record names it");
    assert_eq!(live.worktrees.len(), 1);
}

/// Fix round 1 (I2): within a machine that answered, what was not read is unknown, never
/// none: a leftover whose repository's clone was not read, rows a machine with no clone did
/// not read, processes a helper cannot read and a Docker list not asked.
#[test]
fn what_a_machine_did_not_read_is_unknown_never_none() {
    let state = skipped_21(Some(THEN - DAY));
    let reality = Reality {
        procs_read: false,
        docker: Docker::NoClone,
        ..Reality::default()
    };
    let seen = BTreeMap::from([(Some(host("this-computer")), Seen::Known(reality))]);

    let report = compare(&state, &hosts(), &seen, &at(THEN));

    let (leftovers, _, _, live) = known(&report, "this-computer");
    assert_eq!(leftovers.len(), 1);
    let left = &leftovers[0];
    assert!(!left.worktree_read);
    assert_eq!(
        (&left.rows, &left.procs, &left.containers),
        (&None, &None, &None)
    );
    assert!(!live.rows_read);
    assert_eq!(live.docker, Docker::NoClone);
}

/// Fix round 1 of Task 14 (Ruling R18): a leftover whose worktree was not read has its
/// processes and containers unknown, even where the machine read both.
#[test]
fn an_unread_worktree_has_its_processes_and_containers_unknown() {
    let state = skipped_21(Some(THEN - DAY));
    let reality = Reality {
        procs_read: true,
        docker: Docker::Read,
        ..Reality::default()
    };

    let report = compare(&state, &hosts(), &seen_here(reality), &at(THEN));

    let (leftovers, _, _, live) = known(&report, "this-computer");
    let left = &leftovers[0];
    assert!(!left.worktree_read);
    assert_eq!((&left.procs, &left.containers), (&None, &None));
    assert!(live.procs_read);
}

/// A worktree the card's Keep kept is listed as kept from its fourteenth day, with its age;
/// before that it is in use.
#[test]
fn a_kept_worktree_is_listed_after_fourteen_days() {
    let mut state = skipped_21(Some(THEN));
    state.session_logs[0].kept_at = Some(THEN);
    let seen = seen_here(Reality {
        worktrees: worktrees("acme/demo", CLONE, &["gh-21"]),
        ..Reality::default()
    });

    let early = compare(&state, &hosts(), &seen, &at(THEN + 13 * DAY));
    let (leftovers, kept, _, live) = known(&early, "this-computer");
    assert!(leftovers.is_empty(), "a kept worktree is no leftover");
    assert_eq!(kept.len(), 0);
    assert_eq!(live.worktrees.len(), 1);

    let late = compare(&state, &hosts(), &seen, &at(THEN + 14 * DAY + MINUTE));
    let (_, kept, _, live) = known(&late, "this-computer");
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].days, 14);
    assert_eq!(kept[0].worktree.bytes, Some(1_000_000));
    assert_eq!(live.worktrees.len(), 0);
}

/// A record on a machine that is no longer listed is listed under that machine's name, as
/// unknown; one whose clean up landed names nothing that should be there.
#[test]
fn a_record_on_a_removed_machine_is_listed_under_its_name() {
    let mut state = skipped_21(Some(THEN - DAY));
    state.session_logs[0].host = Some(host("old-box"));
    state.items.insert(id("acme-demo-3"), item(3, "done"));
    let mut cleaned = record("acme-demo-3", "acme/demo", "gh-3", Some("gone-box"), None);
    cleaned.cleaned_at = Some(THEN);
    state.session_logs.push(cleaned);

    let report = compare(&state, &hosts(), &seen_here(Reality::default()), &at(THEN));

    assert_eq!(
        report.machines.get(&Some(host("old-box"))),
        Some(&MachineReport::Unknown)
    );
    assert_eq!(report.machines.get(&Some(host("gone-box"))), None);
    assert_eq!(known(&report, "this-computer").0.len(), 0);
}

/// A process (and a container) in a leftover's worktree is named by it and listed with it, by
/// its program's name only; one in a worktree no record names is not in the record.
#[test]
fn a_process_in_a_leftover_worktree_is_named_by_it() {
    let state = skipped_21(Some(THEN - DAY));
    let proc = |pid: u32, name: &str, command: &str| ProcInfo {
        pid,
        root: worktree_path(CLONE, name),
        command: command.to_owned(),
    };
    let reality = Reality {
        worktrees: worktrees("acme/demo", CLONE, &["gh-21", "gh-7"]),
        procs: vec![
            proc(4100, "gh-21", "/usr/bin/node vite --token=secret"),
            proc(4200, "gh-7", "npm test"),
        ],
        procs_read: true,
        containers: vec![ContainerSeen {
            id: "c1".to_owned(),
            name: "demo-db-1".to_owned(),
            working_dir: worktree_path(CLONE, "gh-21"),
            image: "postgres:16".to_owned(),
            state: Some("running".to_owned()),
        }],
        docker: Docker::Read,
        ..Reality::default()
    };

    let report = compare(&state, &hosts(), &seen_here(reality), &at(THEN));

    let (leftovers, _, unnamed, live) = known(&report, "this-computer");
    let owner = Owner {
        item: id("acme-demo-21"),
        name: "gh-21".to_owned(),
    };
    assert_eq!(
        leftovers[0].procs,
        Some(vec![NamedProc {
            owner: owner.clone(),
            pid: 4100,
            program: "node".to_owned(),
        }])
    );
    assert_eq!(
        leftovers[0].containers,
        Some(vec![NamedContainer {
            owner,
            name: "demo-db-1".to_owned(),
            image: "postgres:16".to_owned(),
            state: Some("running".to_owned()),
        }])
    );
    assert!(unnamed.contains(&Unnamed::Proc {
        pid: 4200,
        program: "npm".to_owned(),
        root: worktree_path(CLONE, "gh-7"),
    }));
    assert_eq!(live.procs.len(), 0);
    assert!(live.procs_read);
    assert_eq!(live.docker, Docker::Read);
}

/// Rulings R7 and R9: a start that may have run leaves a record with no job id; its late row
/// (the record's name, in a clone of its repository) is named by it, so it is listed with the
/// leftover, never as not in the record. The same name in another repository's clone is not.
#[test]
fn a_late_row_of_a_failed_start_is_named_by_its_record() {
    let state = skipped_21(Some(THEN - DAY));
    let reality = Reality {
        worktrees: [
            worktrees("acme/demo", CLONE, &[]),
            worktrees("acme/api", "/home/user/code/api", &[]),
        ]
        .concat(),
        rows: vec![
            row(
                "job-late",
                "gh-21",
                &format!("{CLONE}/.claude/worktrees/gh-21"),
            ),
            row("job-api", "gh-21", "/home/user/code/api"),
        ],
        ..Reality::default()
    };

    let report = compare(&state, &hosts(), &seen_here(reality), &at(THEN));

    let (leftovers, _, unnamed, _) = known(&report, "this-computer");
    assert_eq!(leftovers[0].rows, Some(vec!["job-late".to_owned()]));
    assert_eq!(
        unnamed,
        [Unnamed::Row {
            id: "job-api".to_owned(),
            name: "gh-21".to_owned(),
            state: Some("working".to_owned()),
        }]
    );
}

/// A record that names no machine (stored before user-flow P3 Task 7) belongs to the first
/// machine whose read holds a clone of its repository; with none, to no machine, unknown.
#[test]
fn a_record_with_no_machine_goes_to_the_first_machine_with_the_clone() {
    let state = skipped_21(None);
    let mut seen = seen_here(Reality::default());
    seen.insert(
        Some(host("build-box")),
        answered(Reality {
            worktrees: worktrees("acme/demo", CLONE, &[]),
            ..Reality::default()
        }),
    );
    let mut hostless = state.clone();
    hostless.session_logs[0].host = None;

    let report = compare(&hostless, &hosts(), &seen, &at(THEN));
    assert_eq!(known(&report, "build-box").0.len(), 1);
    assert_eq!(known(&report, "this-computer").0.len(), 0);

    let nowhere = compare(
        &hostless,
        &hosts(),
        &seen_here(Reality::default()),
        &at(THEN),
    );
    assert_eq!(nowhere.machines.get(&None), Some(&MachineReport::Unknown));
}

/// A live Item's things are in use: its session, its worktree, its stage folder and its
/// Worker's port; a stage folder no record names is not in the record.
#[test]
fn a_live_items_things_are_in_use() {
    let mut state = HudState::default();
    let mut working = item(17, "todo");
    let mut worker = Worker::new(WorkerState::Working, None);
    worker.port = Some(5180);
    worker.host = Some(host("this-computer"));
    working.worker = Some(worker);
    state.items.insert(id("acme-demo-17"), working);
    let mut named = record(
        "acme-demo-17",
        "acme/demo",
        "gh-17",
        Some("this-computer"),
        Some(THEN),
    );
    named.ids = vec!["job-17".to_owned()];
    // An inbox doc's attachment folder the record names (final review I6) is in use too.
    named.stages = vec![
        "plan-acme-demo-17".to_owned(),
        "1793534400000-message-m1".to_owned(),
    ];
    state.session_logs = vec![named];
    let staged = |folder: &str| StageInfo {
        folder: folder.to_owned(),
        bytes: 10,
        modified_ms: THEN,
    };
    let reality = Reality {
        worktrees: worktrees("acme/demo", CLONE, &["gh-17"]),
        rows: vec![row("job-17", "gh-17", CLONE)],
        stages: vec![
            staged("plan-acme-demo-17"),
            staged("1793534400000-message-m1"),
            staged("1793534400001-request-r1"),
        ],
        listening: vec![5173, 5180, 5300],
        qa_ports: [5300].into(),
        ..Reality::default()
    };

    let report = compare(&state, &hosts(), &seen_here(reality), &at(THEN));

    let (leftovers, _, unnamed, live) = known(&report, "this-computer");
    assert_eq!(leftovers.len(), 0);
    assert_eq!(live.sessions.len(), 1);
    assert_eq!(live.worktrees.len(), 1);
    assert_eq!(
        live.ports,
        [
            PortSeen {
                port: 5173,
                item: None,
                kind: PortKind::DevServer,
            },
            PortSeen {
                port: 5180,
                item: Some(id("acme-demo-17")),
                kind: PortKind::DevServer,
            },
            PortSeen {
                port: 5300,
                item: None,
                kind: PortKind::QaServer,
            },
        ]
    );
    assert_eq!(
        unnamed,
        [Unnamed::Stage(staged("1793534400001-request-r1"))]
    );
}

/// `docker ps -a --format json` prints one object per line, its labels one string: each
/// container with a Compose project folder is read; a line that does not read is left out.
#[test]
fn the_containers_are_read_from_dockers_lines() {
    let text = concat!(
        r#"{"Command":"\"docker-entrypoint.s…\"","ID":"c1","Image":"postgres","Labels":"com.docker.compose.project=demo,com.docker.compose.project.working_dir=/home/user/code/demo/.claude/worktrees/gh-21,com.docker.compose.service=db","Names":"demo-db-1","State":"running"}"#,
        "\n",
        r#"{"ID":"c2","Labels":"","Names":"loose"}"#,
        "\n",
        r#"{"ID":"c3","Labels":"com.docker.compose.project.working_dir=/home/user/code/demo","Names":"old"}"#,
        "\nnot json\n"
    );
    assert_eq!(
        containers_of(text),
        [
            ContainerSeen {
                id: "c1".to_owned(),
                name: "demo-db-1".to_owned(),
                working_dir: worktree_path(CLONE, "gh-21"),
                image: "postgres".to_owned(),
                state: Some("running".to_owned()),
            },
            ContainerSeen {
                id: "c3".to_owned(),
                name: "old".to_owned(),
                working_dir: PathBuf::from("/home/user/code/demo"),
                image: String::new(),
                state: None,
            }
        ]
    );
    assert_eq!(program_of("/usr/bin/node vite --port 5180"), "node");
    assert_eq!(program_of(""), "");
}

/// `git worktree list --porcelain`: the first worktree is the clone's own, each with its
/// branch; a detached one has none.
#[test]
fn the_worktrees_are_read_from_gits_list() {
    let text = format!(
        "worktree {CLONE}\nHEAD 1111\nbranch refs/heads/main\n\n\
         worktree {CLONE}/.claude/worktrees/gh-21\nHEAD 2222\nbranch refs/heads/worktree-gh-21\n\n\
         worktree {CLONE}/.claude/worktrees/gh-7\nHEAD 3333\ndetached\n\n"
    );
    let read = worktrees_of(&repo("acme/demo"), &text);
    assert_eq!(read, {
        let mut expected = worktrees("acme/demo", CLONE, &["gh-21", "gh-7"]);
        for tree in &mut expected {
            tree.bytes = None;
        }
        expected[2].branch = None;
        expected
    });
    assert!(!is_jarvis_looking(&read[0]));
    assert!(is_jarvis_looking(&read[1]));
    assert_eq!(worktrees_of(&repo("acme/demo"), ""), Vec::new());
}

/// A background row named `name`, its job `id`, running in `cwd`.
fn row(id: &str, name: &str, cwd: &str) -> AgentRow {
    serde_json::from_value(json!({
        "id": id, "name": name, "cwd": cwd, "kind": "background", "state": "working"
    }))
    .unwrap()
}
