//! Polling while the Run waits at the gate (spec §3, Polling; D6, D7) end to end: the engine
//! of `common` served in process (`in_process`, Ruling B-T10b, its poll floor a quarter
//! second), the fake GitHub, the stub `gh` and the fake `claude`. Each test settles a Run at
//! its gate, changes the board on the fake (a card's Status, an issue's text, an Item that
//! comes or goes, a rate limit), and reads what the probes after it did. Every wait reads
//! observable state (a snapshot, the fake's requests or log), bounded. Unix only.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
mod common;
use common::batch;
#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
#[path = "common/in_process.rs"]
mod in_process;

use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use common::{Engine, START_ID, Site, WAIT, card_items, card_row, gate, item, item_of, started};
use serde_json::{Value, json};
use testkit::github::{FakeGithub, IssueEdit, Resource as FakeResource};

/// The rated Item whose rating asks two Questions (`fixtures/claude/acme-demo-17.json`).
const ASKING: &str = "acme-demo-17";
const ASKING_FIRST: &str = "acme-demo-17-1";
const ASKING_SECOND: &str = "acme-demo-17-2";
/// The ratings the recorded board's Run makes before it settles.
const RATINGS: usize = 5;
/// The Item of the other repository, which no other Item of the board waits on or holds:
/// its card can come and go alone.
const API: &str = "acme-api-5";
const API_CARD: &str = "PVTI_acme7_api5";
/// The first gate of a Run.
const GATE: &str = "b1-1";

/// The fake's fixtures but the board's items, the acme/demo issues and their rating facts,
/// which are served from copies in the site, so a test can change them.
const SERVED: [&str; 2] = [
    "project-acme-7-view-2.graphql.json",
    "issues-acme-api.graphql.json",
];

/// The fake GitHub of a test, its board's items, its acme/demo issues and their rating facts
/// served from files in the site.
struct Board {
    fake: FakeGithub,
    items: PathBuf,
    issues: PathBuf,
    facts: PathBuf,
    api_facts: PathBuf,
}

impl Board {
    fn new(site: &Site) -> Self {
        let fake = FakeGithub::start().unwrap();
        for name in SERVED {
            fake.serve_fixture(name).unwrap();
        }
        let board = Self {
            fake,
            items: site.path("project-acme-7-items.graphql.json"),
            issues: site.path("issues-acme-demo.graphql.json"),
            facts: site.path("rating-facts-acme-demo.graphql.json"),
            api_facts: site.path("rating-facts-acme-api.graphql.json"),
        };
        for (file, name) in [
            (&board.items, "project-acme-7-items.graphql.json"),
            (&board.issues, "issues-acme-demo.graphql.json"),
            (&board.facts, "rating-facts-acme-demo.graphql.json"),
            (&board.api_facts, "rating-facts-acme-api.graphql.json"),
        ] {
            let recorded = testkit::github::fixture(name).unwrap();
            fs::write(file, recorded.to_string()).unwrap();
            board.fake.serve_file(file).unwrap();
        }
        // The fake's window resets in an hour, and the client spreads the budget above its
        // reserve over the time left: about a second per unit of probe cost. A window that
        // resets in two minutes spreads to the client's floor ([`POLL`]), so the probes follow
        // each other at the pace the tests were written for. Every test is over long before.
        for resource in [
            FakeResource::Core,
            FakeResource::Graphql,
            FakeResource::Search,
        ] {
            board.fake.set_reset(resource, now_secs() + 120).unwrap();
        }
        board
    }

    /// Changes the served board items with `change`, as a person editing the board would.
    fn change_items(&self, change: impl FnOnce(&mut Value)) {
        Self::change(&self.fake, &self.items, change);
    }

    /// Changes the served acme/demo issues with `change`.
    fn change_issues(&self, change: impl FnOnce(&mut Value)) {
        Self::change(&self.fake, &self.issues, change);
    }

    /// Changes each served rating facts answer, acme/demo's and acme/api's, with `change`.
    fn change_facts(&self, change: impl Fn(&mut Value)) {
        Self::change(&self.fake, &self.facts, &change);
        Self::change(&self.fake, &self.api_facts, &change);
    }

    /// The `ReadRatingFacts` requests of acme/demo#`n` so far.
    fn facts_sent(&self, n: u32) -> usize {
        self.fake
            .requests()
            .iter()
            .filter(|request| {
                request.body.as_ref().is_some_and(|body| {
                    body["operationName"] == "ReadRatingFacts"
                        && body["variables"]["name"] == "demo"
                        && body["variables"]["number"] == n
                })
            })
            .count()
    }

    fn change(fake: &FakeGithub, file: &PathBuf, change: impl FnOnce(&mut Value)) {
        let mut served: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
        change(&mut served);
        fs::write(file, served.to_string()).unwrap();
        fake.serve_file(file).unwrap();
    }

    /// Serves the recorded board items again, as they were before any change.
    fn restore(&self) {
        let recorded = testkit::github::fixture("project-acme-7-items.graphql.json").unwrap();
        self.change_items(|served| *served = recorded);
    }

    /// Takes the card `card` (`PVTI_acme7_api5`) off the board.
    fn remove_card(&self, card: &str) {
        self.change_items(|served| {
            for response in served["responses"].as_array_mut().unwrap() {
                let nodes =
                    response["body"]["data"]["repositoryOwner"]["projectV2"]["items"]["nodes"]
                        .as_array_mut()
                        .unwrap();
                nodes.retain(|node| node["id"] != card);
            }
        });
    }

    /// Serves the recorded board items again but the cards `cards`.
    fn restore_without(&self, cards: &[&str]) {
        let recorded = testkit::github::fixture("project-acme-7-items.graphql.json").unwrap();
        self.change_items(|served| {
            *served = recorded;
            for response in served["responses"].as_array_mut().unwrap() {
                let nodes =
                    response["body"]["data"]["repositoryOwner"]["projectV2"]["items"]["nodes"]
                        .as_array_mut()
                        .unwrap();
                nodes.retain(|node| !cards.iter().any(|card| node["id"] == *card));
            }
        });
    }

    /// Keeps the cards `cards` alone on the recorded board: every other card is taken off.
    fn keep_only(&self, cards: &[&str]) {
        let recorded = testkit::github::fixture("project-acme-7-items.graphql.json").unwrap();
        self.change_items(|served| {
            *served = recorded;
            for response in served["responses"].as_array_mut().unwrap() {
                let nodes =
                    response["body"]["data"]["repositoryOwner"]["projectV2"]["items"]["nodes"]
                        .as_array_mut()
                        .unwrap();
                nodes.retain(|node| cards.iter().any(|card| node["id"] == *card));
            }
        });
    }

    /// acme/demo#17 now waits on #31, the open blocker #15 waits on.
    fn block_asking(&self) {
        self.change_issues(|served| {
            let repository = &mut served["responses"][0]["body"]["data"]["repository"];
            repository["i17"]["blockedBy"] = repository["i15"]["blockedBy"].clone();
        });
    }

    /// The requests of the GraphQL operation `operation` so far.
    fn sent(&self, operation: &str) -> usize {
        self.fake
            .requests()
            .iter()
            .filter(|request| {
                request
                    .body
                    .as_ref()
                    .is_some_and(|body| body["operationName"] == operation)
            })
            .count()
    }

    /// Waits until the fake received more than `count` requests of `operation`.
    fn sent_more(&self, operation: &str, count: usize) {
        let deadline = Instant::now() + WAIT;
        while self.sent(operation) <= count {
            assert!(Instant::now() < deadline, "no new {operation} in time");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Now, in Unix seconds.
fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// The fake `claude`'s fixture that rates acme-demo-17 with two Questions.
fn question_fixture() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/claude/acme-demo-17.json");
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// The site whose fake `claude` rates acme-demo-17 (and acme-api-5) with two Questions.
fn asking_site() -> Site {
    let site = Site::new();
    let two_questions = question_fixture();
    site.rate_as(ASKING, Some(&two_questions));
    site.rate_as(API, Some(&two_questions));
    site
}

/// Serves `site` in process against `board`, starts the batch of [`START_ID`] and reads up to
/// its gate.
fn settled(site: &Site, board: &Board) -> (Engine, Value) {
    let mut engine = in_process::serve(site, &board.fake);
    engine.start(START_ID);
    let settled = engine.settled(START_ID);
    (engine, settled)
}

impl Engine {
    /// The snapshot after the next probe: two more probes served, the first one's result in
    /// (user-flow P3: a probe commits no wake, so the fake's probes are counted). `frame` is
    /// the snapshot the probe follows.
    fn probed_after(&mut self, frame: &Value) -> Value {
        let _ = frame;
        self.after_probes(2)
    }

    /// Reads up to the snapshot of the second probe after now: the reaction the fake was seen
    /// reading for is in, and so is the `Settled` after it, as the Run answers it before its
    /// next probe.
    fn settled_after_change(&mut self) -> Value {
        let now = self.current();
        let first = self.probed_after(&now);
        self.probed_after(&first)
    }

    /// Reads up to the snapshot where the Run waits at a gate other than `frame`'s.
    fn gate_again(&mut self, frame: &Value) -> Value {
        let asked = gate(frame).unwrap()["askedAt"].clone();
        self.until(|next| {
            batch(next)["state"] == "open"
                && gate(next).is_some_and(|gate| gate["askedAt"] != asked)
        })
    }
}

/// The Question `id` of `frame`.
fn question<'a>(frame: &'a Value, id: &str) -> &'a Value {
    &frame["state"]["questions"][id]
}

/// The inbox doc `id` of `frame`'s inbox slice, if it is there.
fn doc<'a>(frame: &'a Value, id: &str) -> Option<&'a Value> {
    frame["inbox"]
        .as_array()?
        .iter()
        .find(|entry| entry["id"] == id)
}

/// Sends the answer doc `id` to the Question `question` as `frame` asked it: `text`, or a
/// clarify.
fn answer(engine: &mut Engine, frame: &Value, id: &str, question: &str, text: Option<&str>) {
    let asked_at = self::question(frame, question)["askedAt"].clone();
    assert!(asked_at.is_string(), "{question} is asked");
    let mut doc = json!({
        "kind": "answer", "question": question, "questionAskedAt": asked_at,
        "answer": text.unwrap_or_default(), "attachments": [],
        "at": "2026-11-01T12:10:00.000Z", "doneAt": null, "note": null});
    if text.is_none() {
        doc["clarify"] = json!(true);
    }
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": doc}));
}

/// The Questions of `frame` about the Item `item`, by id.
fn questions_of(frame: &Value, item: &str) -> Vec<String> {
    frame["state"]["questions"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, question)| question["item"] == item)
        .map(|(id, _)| id.clone())
        .collect()
}

/// The history lines of `item` in `frame`.
fn history(frame: &Value, item: &str) -> Vec<String> {
    common::item(frame, item)["history"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(|line| line.as_str().map(str::to_owned))
        .collect()
}

fn body_edit(body: &str) -> IssueEdit {
    IssueEdit {
        body: Some(body.to_owned()),
        ..IssueEdit::default()
    }
}

/// A Run whose Setup has a board, settled: acme/demo#15 was moved On Hold at its start.
fn moving(site: &Site, board: &Board) -> (Engine, Value) {
    let mut engine = in_process::serve(site, &board.fake);
    engine.set_up_board();
    engine.start(START_ID);
    let settled = engine.settled(START_ID);
    assert!(
        board
            .fake
            .mutations()
            .iter()
            .any(|body| body["variables"]["itemId"] == "PVTI_acme7_15"),
        "the Setup has a board"
    );
    (engine, settled)
}

/// A label, an assignee or a bot moves `updatedAt` without changing the text: the issue is
/// read again, its hash is the same, and nothing is rated; the plan is the same, so the gate
/// stays.
#[test]
fn a_label_change_moves_updated_at_and_rates_nothing() {
    let site = asking_site();
    let board = Board::new(&site);
    let (mut engine, settled) = settled(&site, &board);
    let facts = board.sent("ReadRatingFacts");

    board
        .fake
        .edit_issue("acme/demo#17", IssueEdit::default())
        .unwrap();
    board.sent_more("ReadRatingFacts", facts);
    let after = engine.settled_after_change();

    assert_eq!(item(&after, ASKING), item(&settled, ASKING));
    assert_eq!(after["state"]["questions"], settled["state"]["questions"]);
    assert_eq!(site.calls().len(), RATINGS, "no claude call");
}

/// A change that leaves the plan's text as it is keeps the open gate Question.
#[test]
fn an_unchanged_plan_keeps_the_gate() {
    let site = Site::new();
    let board = Board::new(&site);
    let (mut engine, settled) = settled(&site, &board);
    let issues = board.sent("ReadIssues");

    // acme/demo#10 is closed: done whatever its card says.
    board
        .fake
        .set_status("acme/demo#10", "In Progress")
        .unwrap();
    board.sent_more("ReadIssues", issues);
    let after = engine.settled_after_change();

    assert_eq!(gate(&after), gate(&settled));
    assert_eq!(item(&after, "acme-demo-10")["class"], "done");
}

/// D7: an Item new in the scope is classified and rated, and the plan lists it.
#[test]
fn a_new_item_in_the_scope_is_classified_and_rated() {
    let site = Site::new();
    let board = Board::new(&site);
    board.remove_card(API_CARD);
    let (mut engine, settled) = settled(&site, &board);
    assert!(item(&settled, API).is_null());
    let first = site.calls().len();

    board.restore();
    let rated = engine.until(|frame| item(frame, API)["tier"].is_string());

    let calls = site.logged(first + 1);
    assert_eq!(calls.len(), first + 1);
    assert_eq!(item_of(&calls[first]), API);
    assert_eq!(item(&rated, API)["class"], "todo");
    let replanned = engine.gate_again(&settled);
    assert!(
        card_items(gate(&replanned).unwrap()).contains(&"acme-api-5".to_owned()),
        "the plan lists it"
    );
}

/// The recorded acme/demo#15's one blocker, acme/demo#31, closes: the served issue's
/// `blockedBy` says so (the blocker's close moves no `updatedAt` of #15). Its rating facts are
/// served too (the recorded board never rates the blocked #15): #13's, as #15's.
fn close_the_blocker_of_15(board: &Board) {
    Board::change(&board.fake, &board.facts, |served| {
        let responses = served["responses"].as_array_mut().unwrap();
        let mut facts = responses
            .iter()
            .find(|response| response["variables"]["number"] == 13)
            .unwrap()
            .clone();
        facts["variables"]["number"] = json!(15);
        let issue = &mut facts["body"]["data"]["repository"]["issue"];
        issue["number"] = json!(15);
        issue["url"] = json!("https://github.com/acme/demo/issues/15");
        issue["title"] = json!("Add the audit log");
        issue["blockedBy"]["nodes"] = json!([]);
        issue["projectItems"]["nodes"][0]["fieldValues"]["nodes"][0]["name"] = json!("Todo");
        responses.push(facts);
    });
    board.change_issues(|served| {
        for response in served["responses"].as_array_mut().unwrap() {
            let issue = &mut response["body"]["data"]["repository"]["i15"];
            if issue.is_object() {
                issue["blockedBy"]["nodes"][0]["state"] = json!("CLOSED");
            }
        }
    });
}

/// Issue #30: the probe watches the blocker of a blocked Item whose card is not On Hold (its
/// Setup moves no card): the blocker's close makes it `todo`.
#[test]
fn a_blocked_items_blocker_is_watched_off_hold() {
    let site = Site::new();
    let board = Board::new(&site);
    let (mut engine, settled) = settled(&site, &board);
    assert_eq!(item(&settled, "acme-demo-15")["class"], "blocked");

    // The poll's baseline probe read the blocker open first.
    board.sent_more("ProbeIssues", board.sent("ProbeIssues") + 1);
    close_the_blocker_of_15(&board);
    let freed = engine.until(|frame| item(frame, "acme-demo-15")["class"] != "blocked");

    assert_eq!(item(&freed, "acme-demo-15")["class"], "todo");
}

/// Issue #30: a list batch watches its blocked Item's blocker too.
#[test]
fn a_list_batch_watches_its_blocked_items_blocker() {
    let site = Site::new();
    let board = Board::new(&site);
    let mut engine = in_process::serve(&site, &board.fake);
    engine.start_list(START_ID, &["acme/demo#15", "acme/demo#17"]);
    let _blocked = engine.until(|frame| item(frame, "acme-demo-15")["class"] == "blocked");

    // The poll's baseline probe read the blocker open first.
    board.sent_more("ProbeIssues", board.sent("ProbeIssues") + 1);
    close_the_blocker_of_15(&board);
    let freed = engine.until(|frame| item(frame, "acme-demo-15")["class"] != "blocked");

    assert_eq!(item(&freed, "acme-demo-15")["class"], "todo");
}

/// The recorded acme/demo#15 (blocked by acme/demo#31, which reviewer-a has) gets a comment
/// whose action list gives the fake's viewer a part: its rating facts are served (the recorded
/// board never rates the blocked #15), #13's as #15's with that comment, and its issue changes.
fn give_15_a_part_of_the_viewer(board: &Board) {
    Board::change(&board.fake, &board.facts, |served| {
        let responses = served["responses"].as_array_mut().unwrap();
        let mut facts = responses
            .iter()
            .find(|response| response["variables"]["number"] == 13)
            .unwrap()
            .clone();
        facts["variables"]["number"] = json!(15);
        let issue = &mut facts["body"]["data"]["repository"]["issue"];
        issue["number"] = json!(15);
        issue["url"] = json!("https://github.com/acme/demo/issues/15");
        issue["title"] = json!("Add the audit log");
        issue["comments"]["nodes"] = json!([{
            "author": {"__typename": "User", "login": "bob"},
            "body": "Meeting notes:\n\n- move the event bus to the new host - bob\n- use a \
                     read-only key for the audit frame - acme-demo\n",
        }]);
        responses.push(facts);
    });
    board
        .fake
        .edit_issue("acme/demo#15", IssueEdit::default())
        .unwrap();
}

/// Issue #37 on the fakes: the blocked acme/demo#15's comment gives the user a part, so the
/// split card is asked; its Yes opens the sub-issue assigned to the user, links it to #15, puts
/// it on #15's board with #15's iteration and the Todo Status; it joins the batch as an Item,
/// and #15 reads as an umbrella with its blocker as a link.
#[test]
fn the_split_cards_yes_makes_the_sub_issue_and_the_parent_an_umbrella() {
    let site = Site::new();
    let board = Board::new(&site);
    let (mut engine, settled) = moving(&site, &board);
    assert_eq!(item(&settled, "acme-demo-15")["class"], "blocked");
    let before = board.fake.mutations().len();

    give_15_a_part_of_the_viewer(&board);
    let asked = engine.until(|frame| !question(frame, "split-acme-demo-15-1").is_null());
    let card = question(&asked, "split-acme-demo-15-1");
    assert_eq!(card["question"], "Split your part of #15 into a sub-issue?");
    assert_eq!(card["recommended"], "Yes, make the sub-issue");
    assert!(
        card["draft"]
            .as_str()
            .unwrap()
            .starts_with("Use a read-only key for the audit frame\n\nPart of #15"),
        "{card}"
    );
    assert_eq!(item(&asked, "acme-demo-15")["class"], "blocked");

    answer(
        &mut engine,
        &asked,
        "1793534400037-answer-s",
        "split-acme-demo-15-1",
        Some("Yes, make the sub-issue"),
    );
    let split = engine.until(|frame| {
        history(frame, "acme-demo-15")
            .iter()
            .any(|line| line.starts_with("set #") && line.ends_with("'s Status to Todo"))
    });

    let mutations: Vec<Value> = board.fake.mutations()[before..].to_vec();
    let names: Vec<&str> = mutations
        .iter()
        .map(|mutation| mutation["operationName"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "CreateIssue",
            "AddSubIssue",
            "AddProjectItem",
            "SetIteration",
            "MoveStatus"
        ]
    );
    assert_eq!(
        mutations[0]["variables"]["assigneeIds"],
        json!(["U_acme-demo"])
    );
    assert_eq!(mutations[1]["variables"]["issueId"], "I_acme_demo_15");
    let opened = history(&split, "acme-demo-15")
        .into_iter()
        .find_map(|line| {
            line.strip_prefix("opened #")?
                .split(' ')
                .next()?
                .parse::<u32>()
                .ok()
        })
        .unwrap();
    let child = format!("acme-demo-{opened}");

    let umbrella = engine.until(|frame| {
        item(frame, "acme-demo-15")["class"] == "umbrella" && !common::item(frame, &child).is_null()
    });
    let parent = item(&umbrella, "acme-demo-15");
    assert!(
        parent["links"]
            .as_array()
            .is_some_and(|links| links.iter().any(|link| link["label"] == "Blocked by #31")),
        "{parent}"
    );
    assert_eq!(
        item(&umbrella, &child)["parent"],
        "acme-demo-15",
        "the sub-issue joins the batch under its parent"
    );
}

/// Whether `next` is the line of an Item that waits for its clone (P5-R38).
fn waits_for_its_clone(next: &Value) -> bool {
    next.as_str().is_some_and(|line| {
        line.starts_with("waits for its clone") || line.starts_with("clone failed on ")
    })
}

/// P5-R39: the clone the Tie sends fails (the in-process helper has no git), so the
/// Item that waited for it says so, with git's reason, and "What holds work now" lists it with
/// the wait `cloneFailed`: it never stays at "waits for its clone".
#[test]
fn a_failed_clone_holds_its_item_with_the_reason() {
    let site = Site::new();
    site.set_origin("api", "globex/api");
    let board = Board::new(&site);
    let (mut engine, settled) = settled(&site, &board);
    let failed = |frame: &Value| {
        item(frame, API)["next"]
            .as_str()
            .is_some_and(|line| line.starts_with("clone failed on This machine: "))
    };
    let held = if failed(&settled) {
        settled
    } else {
        engine.until(failed)
    };

    assert_eq!(item(&held, API)["class"], "todo");
    let holds = held["holds"].as_array().cloned().unwrap_or_default();
    assert!(
        holds
            .iter()
            .any(|hold| hold["item"] == API && hold["wait"] == "cloneFailed"),
        "{holds:?}"
    );
}

/// A clone that appears during the live Run is noticed (the user's acceptance): acme/api's
/// clone named another owner's repository at the board read, so acme-api-5 was `blocked` for
/// no local clone, its line naming the near miss. Its remote fixed and the host rescanned, the
/// Item is read again as the board read would now classify it: `todo`, rated, and the plan
/// that lists it asked at the gate again.
#[test]
fn a_clone_a_rescan_finds_reads_its_blocked_item_again_and_rates_it() {
    let site = Site::new();
    site.set_origin("api", "globex/api");
    let board = Board::new(&site);
    let (mut engine, settled) = settled(&site, &board);
    // P5-R38: no machine holds acme/api: the Item waits for its clone.
    assert_eq!(item(&settled, API)["class"], "todo");
    assert!(
        waits_for_its_clone(&item(&settled, API)["next"]),
        "{}",
        item(&settled, API)["next"]
    );
    let first = site.calls().len();

    site.set_origin("api", "acme/api");
    let host = settled["hosts"][0]["name"].clone();
    engine.send(&json!({"type": "host.rescan", "req": "rescan", "name": host}));
    let rated = engine.until(|frame| item(frame, API)["tier"].is_string());

    assert_eq!(item(&rated, API)["class"], "todo");
    assert!(
        site.logged(first + 1)
            .iter()
            .any(|call| item_of(call) == API),
        "acme-api-5 is rated"
    );
    // The start card lists it: the one the batch settled on (it listed the Item that waited),
    // or a later one.
    let listed =
        gate(&rated).is_some_and(|gate| card_items(gate).contains(&"acme-api-5".to_owned()));
    let replanned = if listed {
        rated
    } else {
        engine.gate_again(&settled)
    };
    assert!(
        card_items(gate(&replanned).unwrap()).contains(&"acme-api-5".to_owned()),
        "the plan lists it"
    );
}

/// P3 Task 19, defect C (board.e2e's last case): acme-api-5, `todo` and rated in the first
/// batch, is freed by its close (Ruling R36 keeps its Class). acme/api's clone then goes (its
/// `origin` another owner's, rescanned), and a new batch over the same project reads it
/// waiting for its clone (P5-R38), and it starts from no card: the close took b1's card with
/// it.
#[test]
fn a_freed_item_whose_clone_went_is_blocked_by_the_next_batch() {
    let site = Site::new();
    let board = Board::new(&site);
    let (mut engine, settled) = settled(&site, &board);
    assert_eq!(item(&settled, API)["class"], "todo");
    site.set_origin("api", "globex/api");
    let host = settled["hosts"][0]["name"].clone();
    engine.send(&json!({"type": "host.rescan", "req": "rescan", "name": host}));
    engine.until(|frame| {
        frame["hosts"][0]["clones"]
            .as_array()
            .is_some_and(|clones| !clones.iter().any(|clone| clone["repo"] == "acme/api"))
    });
    engine.send(
        &json!({"type": "inbox.add", "req": "c", "id": "1793534400090-batch-settings-c",
        "doc": {"kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "at": "2026-11-01T12:07:00.000Z", "doneAt": null, "note": null}}),
    );
    engine.until(|frame| {
        frame["state"]["workspace"]["batches"]["b1"]["state"] == "closed"
            && item(frame, API)["batch"].is_null()
    });
    engine.start("1793534400100-start-a2");
    let next = engine.until(|frame| {
        frame["state"]["workspace"]["batches"]["b2"]["state"] == "open"
            && item(frame, API)["batch"] == "b2"
    });

    // P5-R38: it waits for its clone, unrated.
    assert_eq!(item(&next, API)["class"], "todo", "{}", item(&next, API));
    assert!(
        waits_for_its_clone(&item(&next, API)["next"]),
        "{}",
        item(&next, API)
    );
    // The closed b1's card went with its close. b2's card may list it (its rating was kept,
    // Ruling R36): then its row waits for its clone, as the dispatch holds it (P5-R38).
    for question in next["state"]["questions"].as_object().unwrap().values() {
        if question["kind"] != "start" {
            continue;
        }
        for row in question["rows"].as_array().into_iter().flatten() {
            if row["item"] == API {
                assert_eq!(question["batch"], "b2", "{question}");
                assert_eq!(row["startsNow"], false, "{row}");
            }
        }
    }
}

/// The user's own case: a `list` Run of the one issue acme/api#5, its clone's `origin` another
/// owner's. The rescan that finds the clone reads it again: `todo`, rated, and the gate asked.
#[test]
fn a_list_run_of_an_item_with_no_clone_rates_it_once_a_rescan_finds_the_clone() {
    let site = Site::new();
    site.set_origin("api", "globex/api");
    let board = Board::new(&site);
    let mut engine = in_process::serve(&site, &board.fake);
    engine.send(
        &json!({"type": "inbox.add", "req": "s", "id": START_ID, "doc": {
        "kind": "newBatch", "source": {"type": "list", "refs": ["acme/api#5"]},
        "name": null, "newItems": "ask",
        "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null}}),
    );
    let blocked = engine
        .until(|frame| started(frame, START_ID) && waits_for_its_clone(&item(frame, API)["next"]));
    assert_eq!(item(&blocked, API)["class"], "todo");

    site.set_origin("api", "acme/api");
    let host = blocked["hosts"][0]["name"].clone();
    engine.send(&json!({"type": "host.rescan", "req": "rescan", "name": host}));
    let rated = engine.until(|frame| item(frame, API)["tier"].is_string());

    assert_eq!(item(&rated, API)["class"], "todo");
    // P5-R38: the batch settled with the Item waiting for its clone, so its start card lists it
    // already; the rating fills its row.
    let gated =
        if gate(&rated).is_some_and(|gate| card_items(gate).contains(&"acme-api-5".to_owned())) {
            rated.clone()
        } else {
            engine.until(|frame| {
                batch(frame)["state"] == "open"
                    && gate(frame)
                        .is_some_and(|gate| card_items(gate).contains(&"acme-api-5".to_owned()))
            })
        };
    assert_eq!(item(&gated, API)["class"], "todo");
    assert_eq!(
        site.calls()
            .iter()
            .filter(|call| item_of(call) == API)
            .count(),
        1,
        "rated once"
    );
}

/// D7: an Item that left the scope leaves the plan with its Questions: `skipped`, "left the
/// scope" while its issue is open.
#[test]
fn an_item_that_left_the_scope_leaves_the_plan_with_its_questions() {
    let site = asking_site();
    let board = Board::new(&site);
    let (mut engine, settled) = settled(&site, &board);
    assert_eq!(questions_of(&settled, API).len(), 2);

    board.remove_card(API_CARD);
    let left = engine.until(|frame| item(frame, API)["class"] == "skipped");
    let replanned = engine.gate_again(&settled);

    assert_eq!(item(&left, API)["next"], "left the scope");
    assert!(questions_of(&left, API).is_empty(), "its Questions go");
    assert!(!card_items(gate(&replanned).unwrap()).contains(&"acme-api-5".to_owned()));
    assert_eq!(site.calls().len(), RATINGS, "no claude call");
}

/// Ruling B-T11b: a change keeps an answered continue confirm answered. acme-demo-13 is told
/// No (it stays On Hold); a later change elsewhere reads it On Hold with its blockers closed
/// again, and neither asks it again nor undoes the answer.
#[test]
fn a_change_does_not_ask_an_answered_continue_confirm_again() {
    let site = Site::new();
    let board = Board::new(&site);
    let (mut engine, settled) = settled(&site, &board);
    answer(
        &mut engine,
        &settled,
        "1793534400010-answer-c",
        "acme-demo-13-1",
        Some("No"),
    );
    let told = engine.until(|frame| item(frame, "acme-demo-13")["class"] == "skipped");

    board.fake.set_status("acme/demo#17", "Done").unwrap();
    engine.until(|frame| item(frame, ASKING)["class"] == "done");
    let after = engine.gate_again(&told);

    assert_eq!(item(&after, "acme-demo-13")["class"], "skipped");
    assert_eq!(item(&after, "acme-demo-13")["next"], "stays On Hold");
    assert_eq!(questions_of(&after, "acme-demo-13"), ["acme-demo-13-1"]);
    assert_eq!(site.calls().len(), RATINGS, "no claude call");
}

/// A change that alters the plan's text asks the gate again, a new `run-<k>` in place of the
/// open one, with no `notify`: only a Run's first gate rings.
#[test]
fn a_changed_plan_asks_the_gate_again_without_notify() {
    let site = Site::new();
    let board = Board::new(&site);
    let (mut engine, settled) = settled(&site, &board);

    board.fake.set_status("acme/demo#17", "Done").unwrap();
    let replanned = engine.gate_again(&settled);
    engine.current();

    assert!(
        question(&replanned, GATE).is_null(),
        "the old gate is deleted"
    );
    let new_gate = replanned["state"]["questions"]
        .as_object()
        .unwrap()
        .keys()
        .find(|id| id.starts_with("b1-"))
        .unwrap()
        .clone();
    assert_ne!(new_gate, GATE);
    assert!(!card_items(gate(&replanned).unwrap()).contains(&"acme-demo-17".to_owned()));
    let rung: Vec<&Value> = engine
        .notified
        .iter()
        .map(|notify| &notify["question"])
        .collect();
    assert!(
        rung.contains(&&json!(GATE)),
        "the first gate rang: {rung:?}"
    );
    assert!(
        !rung.contains(&&json!(new_gate)),
        "the new one did not: {rung:?}"
    );
}

/// Issue #14's first acceptance line: a clarify answer parks acme-demo-17; then the board
/// gives it an open blocker and its body changes. After the probe's full tick the fake
/// records no mutation and the log no call: no On Hold move, no rating.
#[test]
fn a_parked_item_gets_no_write_in_a_full_tick() {
    let site = asking_site();
    let board = Board::new(&site);
    let (mut engine, settled) = moving(&site, &board);
    answer(
        &mut engine,
        &settled,
        "1793534400010-answer-p",
        ASKING_FIRST,
        None,
    );
    let parked = engine.until(|frame| {
        started(frame, "1793534400010-answer-p")
            && card_row(frame, ASKING).is_some_and(|row| row["questionFirst"] == true)
    });
    let before = board.fake.mutations().len();
    let facts = board.facts_sent(17);

    board.block_asking();
    board
        .fake
        .edit_issue(
            "acme/demo#17",
            body_edit("Store each audit entry, and its user's name."),
        )
        .unwrap();
    engine.until(|frame| item(frame, ASKING)["class"] == "blocked");
    // Blocked, #17 leaves the plan: the gate is asked again at the `Settled` after the change.
    let after = engine.gate_again(&parked);

    assert_eq!(item(&after, ASKING)["class"], "blocked");
    assert_eq!(
        board.facts_sent(17),
        facts,
        "a parked Item's text is not read for a rating"
    );
    assert_eq!(board.fake.mutations().len(), before, "no mutation");
    assert_eq!(site.calls().len(), RATINGS, "no claude call");
    assert!(
        history(&after, ASKING)
            .iter()
            .all(|line| !line.contains("On Hold")),
        "{:?}",
        history(&after, ASKING)
    );
    assert_eq!(item(&after, ASKING)["tier"], item(&settled, ASKING)["tier"]);
}

/// Ruling B-T10a: the On Hold step reads the parked set again at each try of a move, so an
/// Item parked while its own move waits out a rate limit gets no move.
#[test]
fn an_item_parked_while_its_move_waits_gets_no_move() {
    let site = asking_site();
    let board = Board::new(&site);
    let (mut engine, settled) = moving(&site, &board);
    let before = board.fake.mutations().len();
    // Long enough for the clarify to land in it on a slow runner too.
    board.fake.next_secondary_limit_on("MoveStatus", Some(3));

    board.block_asking();
    board
        .fake
        .edit_issue(
            "acme/demo#17",
            body_edit("Store each audit entry, and its user's name."),
        )
        .unwrap();
    engine.until(|frame| frame["github"]["state"] == "limited");
    answer(
        &mut engine,
        &settled,
        "1793534400010-answer-p",
        ASKING_FIRST,
        None,
    );
    let blocked = engine.until(|frame| item(frame, ASKING)["class"] == "blocked");

    assert_eq!(board.sent("MoveStatus"), before + 1, "the one limited try");
    assert_eq!(board.fake.mutations().len(), before, "no mutation");
    assert!(
        history(&blocked, ASKING)
            .iter()
            .all(|line| !line.contains("On Hold")),
        "{:?}",
        history(&blocked, ASKING)
    );
}

/// A repository scope with a label probes the REST list the read sent, at the same URL, with
/// its `etag`: the fake answers `304`, which costs nothing.
#[test]
fn a_repo_scope_probe_is_answered_304() {
    let site = Site::new();
    let fake = FakeGithub::start().unwrap();
    for name in [
        "repo-acme-api-issues.rest.json",
        "issues-acme-api.graphql.json",
        "rating-facts-acme-api.graphql.json",
    ] {
        fake.serve_fixture(name).unwrap();
    }
    let mut engine = in_process::serve(&site, &fake);
    engine.send(
        &json!({"type": "inbox.add", "req": "s", "id": START_ID, "doc": {
        "kind": "newBatch", "source": {"type": "label", "repo": "acme/api", "label": "backend"},
        "name": null, "newItems": "ask",
        "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null}}),
    );
    let settled = engine.until(|frame| batch(frame)["state"] == "open" && started(frame, START_ID));

    let first = engine.probed_after(&settled);
    engine.probed_after(&first);

    let listed: Vec<_> = fake
        .requests()
        .into_iter()
        .filter(|request| request.path == "/repos/acme/api/issues")
        .collect();
    let etag = fake.etag_for("/repos/acme/api/issues").unwrap();
    assert!(
        listed.len() >= 3,
        "the read and two probes: {}",
        listed.len()
    );
    assert!(listed[0].header("if-none-match").is_none());
    for probe in &listed[1..] {
        assert_eq!(probe.header("if-none-match"), Some(etag.as_str()));
        assert_eq!(probe.query, listed[0].query, "the read's URL");
    }
}

/// A Run whose Setup has a board under the write guard, settled: acme/demo#15 "would
/// move" On Hold, and nothing was sent.
fn guarded(site: &Site, board: &Board) -> (Engine, Value) {
    let mut engine = in_process::serve_with(site, &board.fake, true);
    engine.set_up_board();
    engine.start(START_ID);
    let settled = engine.settled(START_ID);
    assert_eq!(would_move(&settled), 1);
    (engine, settled)
}

/// How many "would move" lines acme-demo-15's history has.
fn would_move(frame: &Value) -> usize {
    history(frame, "acme-demo-15")
        .iter()
        .filter(|line| line.starts_with("would move to On Hold"))
        .count()
}

/// Ruling B-T10f: a card the write guard kept from moving is reported once while the board
/// shows it with the Status it had then, whatever else changes on it; once the board shows
/// another Status, it is forgotten, and the board's Status counts.
#[test]
fn a_guarded_card_is_reported_once_while_its_status_stays() {
    let site = Site::new();
    let board = Board::new(&site);
    let (mut engine, _) = guarded(&site, &board);
    let issues = board.sent("ReadIssues");

    board
        .fake
        .edit_issue(
            "acme/demo#15",
            body_edit("The export, with the blocker's API."),
        )
        .unwrap();
    board.sent_more("ReadIssues", issues);
    let edited = engine.settled_after_change();

    assert_eq!(would_move(&edited), 1, "no second line");
    board
        .fake
        .set_status("acme/demo#15", "In Progress")
        .unwrap();
    let moved = engine.until(|frame| would_move(frame) == 2);
    assert_eq!(item(&moved, "acme-demo-15")["class"], "blocked");
    assert_eq!(board.sent("MoveStatus"), 0, "the write guard sends nothing");
    assert_eq!(board.fake.mutations().len(), 0, "no mutation");
}

/// Ruling B-T10f, the other path: a reaction to an Item that came reads the scope again,
/// and the guarded card, its Status the same, is still reported once.
#[test]
fn a_guarded_card_is_reported_once_when_an_item_comes() {
    let site = Site::new();
    let board = Board::new(&site);
    board.remove_card(API_CARD);
    let (mut engine, _) = guarded(&site, &board);

    board.restore();
    engine.until(|frame| item(frame, API)["tier"].is_string());
    let after = engine.settled_after_change();

    assert_eq!(would_move(&after), 1, "no second line");
    assert_eq!(item(&after, "acme-demo-15")["class"], "blocked");
}

/// A reaction whose read fails for good is not paid again at each probe: the probe that saw
/// the change is the new baseline.
#[test]
fn a_reaction_that_fails_for_good_is_not_paid_again() {
    let site = Site::new();
    let board = Board::new(&site);
    let (mut engine, _) = settled(&site, &board);
    board
        .fake
        .next_status_on("ReadIssues", 422, r#"{"message": "Validation Failed"}"#);
    let issues = board.sent("ReadIssues");

    board
        .fake
        .edit_issue("acme/demo#17", IssueEdit::default())
        .unwrap();
    board.sent_more("ReadIssues", issues);
    let now = engine.current();
    let first = engine.probed_after(&now);
    engine.probed_after(&first);

    assert_eq!(board.sent("ReadIssues"), issues + 1, "the one failed read");
}

/// The store file as the engine last committed it: the engine-only fields the snapshot
/// leaves out (a Worker's `pending`).
fn stored(site: &Site) -> Value {
    serde_json::from_str(&fs::read_to_string(site.path("data/store.json")).unwrap()).unwrap()
}

/// Plan 2B's ledger (carried to Plan 2C, Task 2): a `resume` Item with no PR whose message
/// started a Worker on its branch, that start taken back by a dev server that did not come up
/// (the Worker `failed` with the start pending, `rules::dev_served`), keeps that Worker and
/// its pending start across a poll's change: the start runs once the server is up.
#[test]
fn a_resume_item_without_a_pr_keeps_its_branch_start_across_a_poll() {
    let site = asking_site();
    let board = Board::new(&site);
    let dev = common::DevServer::new(&site);
    let mut engine = in_process::serve(&site, &board.fake);
    // `node` exits 1 at once: the script is not there, so the server never comes up.
    engine.set_up(&dev.setup("missing.mjs"));
    engine.start(START_ID);
    engine.settled(START_ID);
    engine.send(
        &json!({"type": "dev.apply", "req": "resume", "patch": {"items": {
        ASKING: {"class": "resume", "rating": {"resumeBranch": "fix/17-audit"}}}}}),
    );
    engine.current_once(|frame| item(frame, ASKING)["class"] == "resume");
    // Before the gate's Yes the message waits (Ruling 2B-U11); the Yes starts it in the same
    // commit as the Todo Items, so its start is one the dev server's check takes back.
    let message = "1793534400008-message-m";
    engine.send(
        &json!({"type": "inbox.add", "req": message, "id": message, "doc": {
        "kind": "message", "item": ASKING, "text": "Rebase it on main.", "attachments": [],
        "at": "2026-11-01T12:09:00.000Z", "doneAt": null, "note": null}}),
    );
    // Ruling R37: the `resume` Item keeps its row on the start card, a row that starts no
    // Worker (`resumes`); its Start lets the waiting message start the Worker on its branch.
    let plan = engine.current_once(|frame| {
        item(frame, ASKING)["next"] == "a message waits for the gate"
            && card_row(frame, ASKING).is_some_and(|row| row["resumes"] == true)
    });
    engine.yes(&plan, "1793534400005-answer-g");
    let taken_back = engine.until(|frame| {
        item(frame, ASKING)["worker"]["state"] == "failed"
            && item(frame, ASKING)["next"]
                .as_str()
                .is_some_and(|next| next.starts_with("dev server did not start"))
    });
    let worker = item(&taken_back, ASKING)["worker"].clone();
    let pending = stored(&site)["hud"]["items"][ASKING]["worker"]["pending"].clone();
    assert_eq!(pending["start"]["type"], "branch", "{pending}");
    assert_eq!(pending["start"]["doc"], message, "{pending}");

    // The board now shows the card In Progress with no PR: its row reads `resume`.
    board
        .fake
        .set_status("acme/demo#17", "In Progress")
        .unwrap();
    let after = engine.settled_after_change();

    let now = item(&after, ASKING);
    assert_eq!(now["class"], "resume");
    assert_eq!(now["pr"], Value::Null, "no PR");
    assert_eq!(now["worker"], worker, "the Worker stays");
    assert_eq!(
        stored(&site)["hud"]["items"][ASKING]["worker"]["pending"],
        pending,
        "its start stays pending"
    );
}

/// Plan 2C, Review Focus 2, P4 Task 7: the report comment moves the issue's `updatedAt`, so a
/// poll sees acme/demo#17 change and reads its row again, which says `todo`. The Research Item
/// that reported keeps its card's state: its done session kept, nothing rated or started for
/// it, past the gate's Yes too.
#[test]
fn a_changed_poll_after_the_report_starts_no_second_session() {
    let site = Site::new();
    let board = Board::new(&site);
    let (mut engine, plan) = settled(&site, &board);
    let item_id = "acme-demo-17";
    engine.send(
        &json!({"type": "dev.apply", "req": "reported", "patch": {"items": {
        item_id: {"flow": "research", "next": "waits for your answer",
            "worker": {"state": "done", "port": null, "id": "fake-cause1",
                "sessionId": "fake-cause1-session", "host": "local", "role": "cause"},
            "research": {"report": {"question": "Why?", "findings": ["A null id."],
                "evidence": [], "next": ["Backfill the ids"]}, "made": [null],
                "posted": true}}}}}),
    );
    engine.current_once(|frame| item(frame, item_id)["next"] == "waits for your answer");
    engine.yes(&plan, "1793534400005-answer-g");
    let ratings = || {
        site.calls()
            .into_iter()
            .filter(common::is_rating)
            .map(|call| item_of(&call))
            .collect::<Vec<String>>()
    };
    let rated = ratings().len();

    board
        .fake
        .edit_issue("acme/demo#17", IssueEdit::default())
        .unwrap();
    let after = engine.settled_after_change();

    let it = item(&after, item_id);
    assert_eq!(
        (&it["class"], &it["next"], &it["worker"]["state"]),
        (
            &json!("todo"),
            &json!("waits for your answer"),
            &json!("done")
        )
    );
    assert_eq!(
        stored(&site)["hud"]["items"][item_id]["research"]["posted"],
        true
    );
    let named_17: Vec<Value> = site
        .bg_calls()
        .into_iter()
        .filter(|call| {
            call["argv"]
                .as_array()
                .unwrap()
                .iter()
                .any(|arg| arg == "gh-17" || arg == "gh-17-cause")
        })
        .collect();
    assert_eq!(
        named_17,
        Vec::<Value>::new(),
        "no session or Worker started again"
    );
    assert!(
        !ratings()[rated..].iter().any(|rated| rated == item_id),
        "not rated again"
    );
}

/// Copies the folder `from` into `to`, as the agents fixtures go into a site's `claude`.
fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The Task 3 review: GitHub (and the fake) move an issue's `updatedAt` on `AddComment`, so
/// the report's own comment (Post as a comment, P4 Task 7) shows in the next probe. Its own
/// writes never wake the poll, as its On Hold moves do not: the probes after the comment read
/// nothing again (no `ReadIssues`, no `ReadRatingFacts`), rate nothing and start nothing.
#[test]
fn a_poll_after_the_report_comment_reads_and_rates_nothing_again() {
    let site = Site::new();
    copy_dir(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/claude-agents"),
        &site.path("claude"),
    );
    for other in [5, 6, 7, 9, 11, 12] {
        site.rate_as(
            &format!("acme-demo-{other}"),
            Some(&json!({"mode": "error"})),
        );
    }
    let fake = common::fake_of(&testkit::github::agents_fixtures_dir());
    for resource in [
        FakeResource::Core,
        FakeResource::Graphql,
        FakeResource::Search,
    ] {
        fake.set_reset(resource, now_secs() + 120).unwrap();
    }
    let mut engine = in_process::serve(&site, &fake);
    engine.set_up(&common::agents_setup());
    engine.start(START_ID);
    engine.settled(START_ID);
    // User-flow P4 (D5): Research is the user's pick before the start.
    let settled = common::change_flow(&mut engine, "acme-api-8", "research");
    engine.yes(&settled, "1793534400005-answer-g");
    let report = |frame: &Value| {
        let card = frame["state"]["questions"]["acme-api-8-report"].clone();
        (card["kind"] == "report").then_some(card)
    };
    let asked = engine.until(|frame| report(frame).is_some());
    let card = report(&asked).unwrap();
    let id = "1793534400006-answer-r";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "answer", "question": "acme-api-8-report", "questionAskedAt": card["askedAt"],
        "answer": "Post as a comment", "attachments": [], "at": "2026-11-01T12:08:00.000Z",
        "doneAt": null, "note": null}}));
    let handed = engine.until(|frame| report(frame).is_some_and(|card| card["posted"] == true));
    // Every `claude` call but the agents lists: a rating, a start or another stop.
    let calls = site.calls().len();
    let bg = site.bg_calls().len();
    let comment = fake
        .requests()
        .iter()
        .rposition(|request| {
            request
                .body
                .as_ref()
                .is_some_and(|body| body["operationName"] == "AddComment")
        })
        .expect("the comment was sent");

    let after = engine.probed_after(&handed);
    let after = engine.probed_after(&after);

    let read_again: Vec<String> = fake.requests()[comment + 1..]
        .iter()
        .filter_map(|request| {
            let operation = request.body.as_ref()?["operationName"].as_str()?.to_owned();
            matches!(operation.as_str(), "ReadIssues" | "ReadRatingFacts").then_some(operation)
        })
        .collect();
    assert_eq!(
        read_again,
        Vec::<String>::new(),
        "its own comment woke the poll"
    );
    let it = item(&after, "acme-api-8");
    assert_eq!(
        (&it["class"], &it["next"]),
        (&json!("todo"), &json!("waits for your answer"))
    );
    assert_eq!(site.calls().len(), calls, "nothing rated again");
    assert_eq!(site.bg_calls().len(), bg, "nothing started again");
}

// Plan 2C Task 9: the On Hold proposal from acme-demo-6's `dependsOn: [5]` on the agents
// board (`fixtures/github-agents/`, `fixtures/claude-agents/acme-demo-6.json`).

const DEPENDS: &str = "acme-demo-6";

/// A Run over the agents board, the write guard on when `guard`, settled at its gate: every
/// rating but acme-demo-6's failed at this site, so its proposal is the one Question.
fn depends_settled(site: &Site, fake: &FakeGithub, guard: bool) -> (Engine, Value) {
    copy_dir(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/claude-agents"),
        &site.path("claude"),
    );
    for other in [
        "acme-api-8",
        "acme-demo-5",
        "acme-demo-7",
        "acme-demo-9",
        "acme-demo-11",
        "acme-demo-12",
    ] {
        site.rate_as(other, Some(&json!({"mode": "error"})));
    }
    for resource in [
        FakeResource::Core,
        FakeResource::Graphql,
        FakeResource::Search,
    ] {
        fake.set_reset(resource, now_secs() + 120).unwrap();
    }
    let mut engine = in_process::serve_with(site, fake, guard);
    engine.set_up(&common::agents_setup());
    engine.start(START_ID);
    let settled = engine.settled(START_ID);
    (engine, settled)
}

/// The On Hold proposal of `frame`, by its evidence's lead: its id and the Question.
fn proposal_of(frame: &Value) -> Option<(String, Value)> {
    frame["state"]["questions"]
        .as_object()?
        .iter()
        .find(|(_, question)| {
            question["evidence"]
                .as_str()
                .is_some_and(|evidence| evidence.starts_with("On Hold proposal"))
        })
        .map(|(id, question)| (id.clone(), question.clone()))
}

/// Answers `question` (`asked`) with `answer`, as the doc `id`.
fn answer_with(engine: &mut Engine, id: &str, question: &str, asked: &Value, answer: &str) {
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "answer", "question": question, "questionAskedAt": asked["askedAt"],
        "answer": answer, "attachments": [], "at": "2026-11-01T12:08:00.000Z",
        "doneAt": null, "note": null}}));
}

/// The operation names of the mutations the fake applied, in order.
fn mutation_names(fake: &FakeGithub) -> Vec<String> {
    fake.mutations()
        .iter()
        .map(|mutation| mutation["operationName"].as_str().unwrap().to_owned())
        .collect()
}

/// 2C-U11, Done-when 7 on the fakes: acme-demo-6's rating names #5, open on the board, so
/// its proposal is asked before the gate (the read counts in the settle set); Yes links #5,
/// moves the card and comments, in that order, and the Item is `blocked` "On Hold until #5".
/// The poll's own writes never wake it; a later edit of #6 reads it blocked by #5.
#[test]
fn the_proposals_yes_writes_on_the_fake_in_order() {
    let site = Site::new();
    let fake = common::fake_of(&testkit::github::agents_fixtures_dir());
    let (mut engine, settled) = depends_settled(&site, &fake, false);
    let (question, asked) = proposal_of(&settled).expect("the proposal, before the gate");
    assert_eq!(
        asked["question"],
        "Show the new payment methods: put #6 On Hold until #5?"
    );
    assert_eq!(asked["item"], DEPENDS);

    answer_with(
        &mut engine,
        "1793534400006-answer-h",
        &question,
        &asked,
        "Yes",
    );
    let held = engine.until(|frame| item(frame, DEPENDS)["next"] == "On Hold until #5");

    assert_eq!(item(&held, DEPENDS)["class"], "blocked");
    assert_eq!(
        mutation_names(&fake),
        ["LinkBlocker", "MoveStatus", "AddComment"]
    );
    let mutations = fake.mutations();
    assert_eq!(mutations[0]["variables"]["issueId"], "I_acme_demo_6");
    assert_eq!(
        mutations[0]["variables"]["blockingIssueId"],
        "I_acme_demo_5"
    );
    assert_eq!(
        mutations[2]["variables"]["body"],
        format!(
            "{}\n\n<!-- jarvis: on hold -->",
            asked["draft"].as_str().unwrap()
        ),
        "the confirm's draft is the comment, with the hold's marker"
    );
    let requests = fake.requests().len();
    let after = engine.probed_after(&held);
    let after = engine.probed_after(&after);
    let read_again: Vec<String> = fake.requests()[requests..]
        .iter()
        .filter_map(|request| {
            let operation = request.body.as_ref()?["operationName"].as_str()?.to_owned();
            matches!(operation.as_str(), "ReadIssues" | "ReadRatingFacts").then_some(operation)
        })
        .collect();
    assert_eq!(
        read_again,
        Vec::<String>::new(),
        "its own writes woke the poll"
    );
    assert_eq!(item(&after, DEPENDS)["next"], "On Hold until #5");

    fake.edit_issue("acme/demo#6", IssueEdit::default())
        .unwrap();
    let changed = engine.settled_after_change();

    // #5 is assigned to the fake's viewer, so the board's word is `chained` after it.
    let it = item(&changed, DEPENDS);
    assert_eq!(it["class"], "chained", "{it}");
    assert!(
        it["next"]
            .as_str()
            .is_some_and(|next| next.starts_with("after acme/demo#5")),
        "the next read shows #6 blocked by #5: {it}"
    );
}

/// Fix round (Task 9, finding 2): GitHub refuses the link, so the card is not moved (a card
/// at the hold word with no blocker reads as the user's own hold, which no retry links
/// again); the comment still goes, and the Item waits for a `retry`.
#[test]
fn a_refused_link_moves_no_card() {
    let site = Site::new();
    let fake = common::fake_of(&testkit::github::agents_fixtures_dir());
    let (mut engine, settled) = depends_settled(&site, &fake, false);
    let (question, asked) = proposal_of(&settled).expect("the proposal");
    fake.next_status_on("LinkBlocker", 422, r#"{"message": "Validation Failed"}"#);

    answer_with(
        &mut engine,
        "1793534400006-answer-h",
        &question,
        &asked,
        "Yes",
    );
    // Re-review of the Task 9 fixes, minor 7: no comment either while no blocker is
    // linked; `retry` sends both once a link lands.
    let held = engine.until(|frame| {
        history(frame, DEPENDS)
            .iter()
            .any(|line| line == "could not comment on #6: no blocker is linked")
    });

    assert_eq!(mutation_names(&fake), Vec::<String>::new());
    assert_eq!(
        item(&held, DEPENDS)["next"],
        "could not put the Item On Hold; `retry` sends it again"
    );
    let lines = history(&held, DEPENDS);
    assert!(
        lines.contains(&"not moved to On Hold: no blocker is linked".to_owned()),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("could not link #5")),
        "{lines:?}"
    );
}

/// Fix round (Task 9, finding 3): the engine stopped after the hold's writes landed and
/// before their result was committed. The resumed Board commit sends nothing on a guess: it
/// reads the issue's comments for the hold's marker, its `blockedBy` and the card's Status,
/// writes what landed and sends only the rest: here nothing, never a second comment.
#[test]
fn a_restart_mid_hold_reads_what_landed_and_sends_nothing_twice() {
    let site = Site::new();
    let fake = common::fake_of(&testkit::github::agents_fixtures_dir());
    let (mut engine, settled) = depends_settled(&site, &fake, false);
    let (question, asked) = proposal_of(&settled).expect("the proposal");
    answer_with(
        &mut engine,
        "1793534400006-answer-h",
        &question,
        &asked,
        "Yes",
    );
    engine.until(|frame| item(frame, DEPENDS)["next"] == "On Hold until #5");
    drop(engine);
    let landed = [
        "linked #5",
        "moved to On Hold: blocked by #5",
        "commented on #6",
    ];
    // The store as it stood mid-writes: the Yes taken, no result line.
    let mut file = stored(&site);
    let it = &mut file["hud"]["items"][DEPENDS];
    it["next"] = json!("putting On Hold");
    it["history"]
        .as_object_mut()
        .unwrap()
        .retain(|_, line| !landed.contains(&line.as_str().unwrap()));
    fs::write(site.path("data/store.json"), file.to_string()).unwrap();

    let mut engine = in_process::serve(&site, &fake);
    let held = engine.current_once(|frame| item(frame, DEPENDS)["next"] == "On Hold until #5");

    assert_eq!(
        mutation_names(&fake),
        ["LinkBlocker", "MoveStatus", "AddComment"],
        "nothing sent twice"
    );
    let lines = history(&held, DEPENDS);
    for line in landed {
        assert!(lines.contains(&line.to_owned()), "{line}: {lines:?}");
    }
}

/// The write guard: the `dependsOn` read and the node-id reads run (reads), no mutation is
/// sent, and Yes still blocks the Item with the "would" lines (2C-U5).
#[test]
fn the_reads_run_under_the_guard_and_no_mutation_is_sent() {
    let site = Site::new();
    let fake = common::fake_of(&testkit::github::agents_fixtures_dir());
    let (mut engine, settled) = depends_settled(&site, &fake, true);
    let (question, asked) = proposal_of(&settled).expect("the proposal, under the guard too");

    answer_with(
        &mut engine,
        "1793534400006-answer-h",
        &question,
        &asked,
        "Yes",
    );
    let held = engine.until(|frame| item(frame, DEPENDS)["next"] == "On Hold until #5");

    assert_eq!(fake.mutations(), Vec::<Value>::new());
    let reads = fake
        .requests()
        .iter()
        .filter(|request| {
            request
                .body
                .as_ref()
                .is_some_and(|body| body["operationName"] == "IssueIds")
        })
        .count();
    assert!(reads >= 2, "the dependsOn read and the hold's ids: {reads}");
    let lines: Vec<&str> = item(&held, DEPENDS)["history"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(Value::as_str)
        .collect();
    for line in [
        "would link #5",
        "would move to On Hold: blocked by #5",
        "would comment on #6",
    ] {
        assert!(lines.contains(&line), "{line}: {lines:?}");
    }
}

// Plan 2C Task 10: a Worker's `BLOCKED:` asks the On Hold proposal (2C-U11, 2C-U12), and
// the held Worker is resumed when its blockers close (2C-U13), on the agents board:
// `fixtures/claude-agents/workers/gh-11.json` (the auth service, `repo: acme/api`) and
// `gh-12.json` (waits for acme/demo#5).

/// A Run over the agents board, Max starts 1, past its gate: every rating but `only`'s
/// failed at this site, so `only`'s Worker is the one start; returned once its `BLOCKED:`
/// asked the proposal.
fn blocked_asked(site: &Site, fake: &FakeGithub, only: &str) -> (Engine, Value) {
    copy_agents(site);
    blocked_asked_copied(site, fake, only)
}

/// The fake `claude`'s agents set (`fixtures/claude-agents/`) in `site`'s fixtures folder.
fn copy_agents(site: &Site) {
    copy_dir(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/claude-agents"),
        &site.path("claude"),
    );
}

/// [`blocked_asked`] over the fixtures `site` holds already.
fn blocked_asked_copied(site: &Site, fake: &FakeGithub, only: &str) -> (Engine, Value) {
    for other in [
        "acme-api-8",
        "acme-demo-5",
        "acme-demo-6",
        "acme-demo-7",
        "acme-demo-9",
        "acme-demo-11",
        "acme-demo-12",
    ] {
        if other != only {
            site.rate_as(other, Some(&json!({"mode": "error"})));
        }
    }
    for resource in [
        FakeResource::Core,
        FakeResource::Graphql,
        FakeResource::Search,
    ] {
        fake.set_reset(resource, now_secs() + 120).unwrap();
    }
    let mut engine = in_process::serve(site, fake);
    engine.set_up(&common::agents_setup());
    engine.start(START_ID);
    let settled = engine.settled(START_ID);
    engine.yes(&settled, "1793534400005-answer-g");
    let asked = engine.until(|frame| proposal_of(frame).is_some());
    (engine, asked)
}

/// The `--resume` calls the fake logged.
fn resumes(site: &Site) -> Vec<Value> {
    site.bg_calls()
        .into_iter()
        .filter(|call| {
            call["argv"]
                .as_array()
                .unwrap()
                .iter()
                .any(|arg| arg == "--resume")
        })
        .collect()
}

/// gh-12's `BLOCKED:` names acme/demo#5: the proposal names it, and Yes links it, moves the
/// card and comments: no issue opened.
#[test]
fn a_blocked_naming_an_issue_links_it_on_yes() {
    let site = Site::new();
    let fake = common::fake_of(&testkit::github::agents_fixtures_dir());
    let (mut engine, asked) = blocked_asked(&site, &fake, "acme-demo-12");
    let (question, proposal) = proposal_of(&asked).unwrap();
    assert_eq!(proposal["item"], "acme-demo-12");
    assert!(
        proposal["question"]
            .as_str()
            .unwrap()
            .ends_with(": put #12 On Hold until #5?"),
        "{proposal}"
    );
    assert_eq!(item(&asked, "acme-demo-12")["worker"]["state"], "blocked");

    answer_with(
        &mut engine,
        "1793534400006-answer-h",
        &question,
        &proposal,
        "Yes",
    );
    let held = engine.until(|frame| item(frame, "acme-demo-12")["next"] == "On Hold until #5");

    // The first is the claim's move of #12's card to In Progress, at the gate's Yes (spec
    // §9.1; the agents board assigns every issue to the viewer already).
    assert_eq!(
        mutation_names(&fake),
        ["MoveStatus", "LinkBlocker", "MoveStatus", "AddComment"]
    );
    assert_eq!(
        fake.mutations()[0]["variables"]["itemId"],
        "PVTI_acme7_demo_12"
    );
    assert_eq!(
        fake.mutations()[1]["variables"]["blockingIssueId"],
        "I_acme_demo_5"
    );
    assert_eq!(item(&held, "acme-demo-12")["worker"]["state"], "done");
}

/// gh-11's `BLOCKED:` names no issue and the broken repository acme/api (under the Item's
/// owner, readable with issues on): the proposal names acme/api, and Yes opens the issue
/// there, links it, moves the card and comments.
#[test]
fn a_blocked_with_a_readable_repo_opens_the_issue_there_on_yes() {
    let site = Site::new();
    let fake = common::fake_of(&testkit::github::agents_fixtures_dir());
    let (mut engine, asked) = blocked_asked(&site, &fake, "acme-demo-11");
    let (question, proposal) = proposal_of(&asked).unwrap();
    assert!(
        proposal["question"]
            .as_str()
            .unwrap()
            .ends_with(": put #11 On Hold and open an issue in acme/api?"),
        "{proposal}"
    );

    answer_with(
        &mut engine,
        "1793534400006-answer-h",
        &question,
        &proposal,
        "Yes",
    );
    let held = engine.until(|frame| {
        item(frame, "acme-demo-11")["next"]
            .as_str()
            .is_some_and(|next| next.starts_with("On Hold until acme/api#"))
    });

    // The first is the claim's move of #11's card to In Progress, at the gate's Yes.
    assert_eq!(
        mutation_names(&fake),
        [
            "MoveStatus",
            "CreateIssue",
            "LinkBlocker",
            "MoveStatus",
            "AddComment"
        ]
    );
    let created = &fake.mutations()[1]["variables"];
    assert_eq!(created["repositoryId"], "R_acme_api");
    assert_eq!(
        created["title"],
        "Blocks acme/demo#11: the auth service returns 500 on login"
    );
    let lines = history(&held, "acme-demo-11");
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("opened #") && line.ends_with(" in acme/api")),
        "{lines:?}"
    );
}

/// Issue #151: gh-11's Worker drafts the issue above its `BLOCKED:` line. The card shows the
/// draft before the Yes, and the issue opened in acme/api carries the draft's own title and
/// body, never Jarvis's status note.
#[test]
fn a_workers_issue_draft_is_what_opens_in_the_other_repository() {
    let site = Site::new();
    let fake = common::fake_of(&testkit::github::agents_fixtures_dir());
    copy_agents(&site);
    site.worker_as(
        "gh-11",
        Some(&json!({"turns": [{"delayMs": 500,
            "text": "The login test cannot pass.\n\nNew issue:\nTitle: Login answers 500 when the session store is down\n\n## Cause\n\n`src/login.rs:42` unwraps the store.\n\n## Fix\n\nReturn 503.\n\nBLOCKED: #11 waits for the auth service | repo: acme/api"}]})),
    );
    let (mut engine, asked) = blocked_asked_copied(&site, &fake, "acme-demo-11");
    let (question, proposal) = proposal_of(&asked).unwrap();
    assert!(
        proposal["evidence"]
            .as_str()
            .unwrap()
            .contains("Issue to open: Login answers 500 when the session store is down\n## Cause"),
        "{proposal}"
    );

    answer_with(
        &mut engine,
        "1793534400006-answer-h",
        &question,
        &proposal,
        "Yes",
    );
    engine.until(|frame| {
        item(frame, "acme-demo-11")["next"]
            .as_str()
            .is_some_and(|next| next.starts_with("On Hold until acme/api#"))
    });

    let created = &fake.mutations()[1]["variables"];
    assert_eq!(created["repositoryId"], "R_acme_api");
    assert_eq!(
        created["title"],
        "Login answers 500 when the session store is down"
    );
    let body = created["body"].as_str().unwrap();
    assert!(body.starts_with("## Cause\n\n`src/login.rs:42` unwraps the store."));
    assert!(body.contains("Found by the Worker on acme/demo#11."));
}

/// Ruling 2C-P10: a `repo:` the token cannot read: the issue opens in the Item's own
/// repository, and the proposal says why before the Yes.
#[test]
fn an_unreadable_repo_falls_back_to_the_items_and_says_so() {
    let site = Site::new();
    let fake = common::fake_of(&testkit::github::agents_fixtures_dir());
    copy_agents(&site);
    site.worker_as(
        "gh-11",
        Some(&json!({"turns": [{"delayMs": 500,
            "text": "BLOCKED: the auth service returns 500 on login | repo: acme/vault"}]})),
    );
    let (_engine, asked) = blocked_asked_copied(&site, &fake, "acme-demo-11");
    let (_, proposal) = proposal_of(&asked).unwrap();

    assert!(
        proposal["question"]
            .as_str()
            .unwrap()
            .ends_with(": put #11 On Hold and open an issue in acme/demo?"),
        "{proposal}"
    );
    assert!(
        proposal["evidence"]
            .as_str()
            .unwrap()
            .contains("acme/vault cannot be read: the issue opens in acme/demo"),
        "{proposal}"
    );
    assert_eq!(
        mutation_names(&fake),
        ["MoveStatus"],
        "nothing before the Yes but the claim's move of #11's card"
    );
    assert_eq!(
        fake.mutations()[0]["variables"]["itemId"],
        "PVTI_acme7_demo_11"
    );
}

/// A `BLOCKED:` naming an issue in a repository the token cannot read and an open one in
/// the Item's own: the unreadable repository's refs are left out (the evidence says so), and
/// the open one is proposed: no failed read, no escalation, no second start.
#[test]
fn an_unreadable_repos_refs_are_dropped_and_the_readable_one_is_proposed() {
    let site = Site::new();
    let fake = common::fake_of(&testkit::github::agents_fixtures_dir());
    copy_agents(&site);
    site.worker_as(
        "gh-12",
        Some(&json!({"turns": [{"delayMs": 500,
            "text": "BLOCKED: needs acme/vault#3 and #5"}]})),
    );
    let (_engine, asked) = blocked_asked_copied(&site, &fake, "acme-demo-12");
    let (_, proposal) = proposal_of(&asked).unwrap();

    assert!(
        proposal["question"]
            .as_str()
            .unwrap()
            .ends_with(": put #12 On Hold until #5?"),
        "{proposal}"
    );
    assert!(
        proposal["evidence"]
            .as_str()
            .unwrap()
            .ends_with("\nacme/vault cannot be read: its issues are left out"),
        "{proposal}"
    );
    assert_eq!(item(&asked, "acme-demo-12")["worker"]["state"], "blocked");
}

/// 2C-U13 end to end: gh-12 held On Hold until #5; the fake closes #5, so the board reads
/// the held Item's blockers closed and 1b's continue `confirm` is asked; its Yes resumes
/// gh-12 on its session (`--bg --resume <sessionId>`, no other flag) with the continue text
/// on stdin, counts no start, and its next turn lands (its `PR:` line).
#[test]
fn a_held_items_blockers_close_and_continue_resumes_gh_12() {
    let site = Site::new();
    site.publishable();
    let fake = common::fake_of(&testkit::github::agents_fixtures_dir());
    let (mut engine, asked) = blocked_asked(&site, &fake, "acme-demo-12");
    let (question, proposal) = proposal_of(&asked).unwrap();
    answer_with(
        &mut engine,
        "1793534400006-answer-h",
        &question,
        &proposal,
        "Yes",
    );
    let held = engine.until(|frame| item(frame, "acme-demo-12")["next"] == "On Hold until #5");
    let session = item(&held, "acme-demo-12")["worker"]["sessionId"].clone();
    let bg = site.bg_calls().len();

    fake.edit_issue(
        "acme/demo#5",
        IssueEdit {
            state: Some(testkit::github::IssueState::Closed),
            ..IssueEdit::default()
        },
    )
    .unwrap();
    let continue_of = |frame: &Value| {
        frame["state"]["questions"]
            .as_object()
            .unwrap()
            .iter()
            .find(|(_, q)| {
                q["item"] == "acme-demo-12" && q["evidence"] == "on hold, its blockers are closed"
            })
            .map(|(id, q)| (id.clone(), q.clone()))
    };
    let asking = engine.until(|frame| continue_of(frame).is_some());
    let (continue_id, confirm) = continue_of(&asking).unwrap();
    assert_eq!(
        confirm["question"],
        "The blockers of #12 are closed. Continue #12?"
    );
    assert_eq!(item(&asking, "acme-demo-12")["worker"]["state"], "done");

    answer_with(
        &mut engine,
        "1793534400007-answer-c",
        &continue_id,
        &confirm,
        "Yes",
    );
    let _landed = engine.until(|frame| item(frame, "acme-demo-12")["class"] == "in-review");

    let resumed = resumes(&site);
    assert_eq!(resumed.len(), 1, "{resumed:?}");
    let argv: Vec<&str> = resumed[0]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    // Every resume is a named copy with the push lock (P1 Task 8, F9).
    assert_eq!(
        argv[1..6],
        [
            "--bg",
            "--resume",
            session.as_str().unwrap(),
            "--name",
            "gh-12"
        ],
        "{argv:?}"
    );
    let at = argv.iter().position(|arg| *arg == "--settings").unwrap();
    assert!(argv[at + 1].contains("jarvis-no-push"), "{argv:?}");
    assert!(
        resumed[0]["stdin"]
            .as_str()
            .unwrap()
            .starts_with("The blockers #5 are closed: continue your work on this branch."),
        "{}",
        resumed[0]["stdin"]
    );
    assert_eq!(site.bg_calls().len(), bg + 1, "one resume, no new Worker");
}

// Plan 3A Task 5: the probe's PR lines, the facts reads and their budget.

/// The PRs the `fixtures/github-prs/` board's Run follows: acme/demo#21's, #22's (another
/// person's) and #27's. #26's PR #36 is a draft: the row reads `resume`, and nothing follows it.
const FOLLOWED: [u32; 3] = [31, 32, 37];

/// The facts reads of each followed PR once a Run settled at its gate: the Board commit's
/// (`Work::ReadPr`, at once) and the first probe's that saw its line (a line new to the
/// baseline is read: the Board commit's read may predate it).
const BASELINE_READS: usize = 2;

/// The GraphQL operation of `request`, if any.
fn operation(request: &testkit::github::RecordedRequest) -> Option<String> {
    request
        .body
        .as_ref()
        .and_then(|body| body["operationName"].as_str().map(str::to_owned))
}

/// The `PrFacts` reads of acme/demo's PR `number` in `requests`.
fn facts_in(requests: &[testkit::github::RecordedRequest], number: u32) -> usize {
    requests
        .iter()
        .filter(|request| {
            operation(request).as_deref() == Some("PrFacts")
                && request.body.as_ref().is_some_and(|body| {
                    body["variables"]["name"] == "demo" && body["variables"]["number"] == number
                })
        })
        .count()
}

/// The `PrFacts` reads of acme/demo's PR `number` so far.
fn facts_reads(fake: &FakeGithub, number: u32) -> usize {
    facts_in(&fake.requests(), number)
}

/// Waits, bounded, until `done` holds of what `fake` was asked.
fn until_fake(fake: &FakeGithub, done: impl Fn(&FakeGithub) -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done(fake) {
        assert!(
            Instant::now() < deadline,
            "timed out: {:?}",
            FOLLOWED.map(|n| facts_reads(fake, n))
        );
        thread::sleep(Duration::from_millis(50));
    }
}

/// A Run over the `fixtures/github-prs/` board, settled at its gate, once the Board commit
/// and the first probe that saw the PR lines read each followed PR's facts.
fn prs_settled(site: &Site) -> (Engine, FakeGithub) {
    prs_settled_on(site, &testkit::github::prs_fixtures_dir())
}

/// As [`prs_settled`], over the fake folder `dir`.
fn prs_settled_on(site: &Site, dir: &std::path::Path) -> (Engine, FakeGithub) {
    prs_settled_with(site, dir, false)
}

/// The prs fake over `dir`, its budgets resetting in two minutes.
fn prs_fake_on(dir: &std::path::Path) -> FakeGithub {
    let fake = common::fake_of(dir);
    for resource in [
        FakeResource::Core,
        FakeResource::Graphql,
        FakeResource::Search,
    ] {
        fake.set_reset(resource, now_secs() + 120).unwrap();
    }
    fake
}

/// As [`prs_settled_on`], with the write guard on when `write_guard`.
fn prs_settled_with(site: &Site, dir: &std::path::Path, write_guard: bool) -> (Engine, FakeGithub) {
    let fake = prs_fake_on(dir);
    let mut engine = in_process::serve_with(site, &fake, write_guard);
    engine.start(START_ID);
    engine.settled(START_ID);
    until_fake(&fake, |fake| {
        FOLLOWED
            .iter()
            .all(|number| facts_reads(fake, *number) >= BASELINE_READS)
    });
    (engine, fake)
}

/// A Run over the `fixtures/github-prs/` board whose GraphQL budget is at the reserve from
/// before the engine starts, its reset past this test's wait: the client sends no probe, so
/// each facts read is a user read (`Work::ReadPr`), with no probe after it to race.
/// Returns once it settled at its gate and each followed PR was read once.
fn prs_settled_at_the_reserve(site: &Site) -> (Engine, FakeGithub) {
    let fake = prs_fake_on(&testkit::github::prs_fixtures_dir());
    // The reserve of 5,000 is 1,000.
    fake.set_reset(FakeResource::Graphql, now_secs() + 300)
        .unwrap();
    fake.set_remaining(FakeResource::Graphql, 1000);
    let mut engine = in_process::serve_with(site, &fake, false);
    engine.start(START_ID);
    engine.settled(START_ID);
    until_fake(&fake, |fake| {
        FOLLOWED
            .iter()
            .all(|number| facts_reads(fake, *number) >= 1)
    });
    (engine, fake)
}

/// The `ProbePulls` the fake served: one per probe that read the followed PRs' lines.
fn pulls_probes(fake: &FakeGithub) -> usize {
    fake.requests()
        .iter()
        .filter(|request| operation(request).as_deref() == Some("ProbePulls"))
        .count()
}

impl Engine {
    /// Reads up to the snapshot of the second probe after now.
    fn two_probes_later(&mut self) -> Value {
        let now = self.current();
        let first = self.probed_after(&now);
        self.probed_after(&first)
    }
}

/// Final review I1: the Board commit reads each followed PR at once (`Work::ReadPr`), not a
/// later probe: the baseline probe of a fresh Run follows no PR yet, and its PR lines are only
/// the next probe's. At the reserve no probe goes out, so each read is the Board commit's.
/// (CI speed Task 6: the test read before the second probe once, which a 250 ms test floor
/// let a loaded machine reorder; the reads all came, only later than that probe.)
#[test]
fn a_fresh_board_commit_reads_each_followed_pr_at_once() {
    let site = Site::new();
    let (_engine, fake) = prs_settled_at_the_reserve(&site);

    let ops: Vec<String> = fake.requests().iter().filter_map(operation).collect();
    assert_eq!(
        pulls_probes(&fake),
        0,
        "no probe read the PR lines: {ops:?}"
    );
    for number in FOLLOWED {
        assert_eq!(facts_reads(&fake, number), 1, "PR #{number}: {ops:?}");
    }
}

/// The baseline is each followed PR's first line: the Board commit's read and the first
/// probe's line read each ([`BASELINE_READS`]), and a probe that sees the same lines reads
/// none again.
#[test]
fn the_baseline_reads_each_followed_pr_once() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled(&site);

    engine.two_probes_later();

    for number in FOLLOWED {
        assert_eq!(facts_reads(&fake, number), BASELINE_READS, "PR #{number}");
    }
    assert_eq!(
        facts_reads(&fake, 36),
        0,
        "a `resume` Item's draft is not followed"
    );
    assert!(
        fake.requests()
            .iter()
            .any(|request| operation(request).as_deref() == Some("ProbePulls")),
        "the probe reads the PR lines"
    );
}

/// The gate's Yes reads each followed PR again (`Work::ReadPr`), past the baseline's read (PR #31
/// is read once more after Task 10 resolves its Copilot thread).
#[test]
fn the_gates_yes_reads_each_followed_pr_again() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled(&site);
    let plan = engine.current();

    engine.yes(&plan, "1793534400005-answer-g");

    until_fake(&fake, |fake| {
        FOLLOWED
            .iter()
            .all(|number| facts_reads(fake, *number) > BASELINE_READS)
    });
}

/// Sends a `flows` doc `id` of acme/demo whose step 12 (Follow CI and reviews) takes other
/// PRs `other_prs` (a `repoSettings` value until user-flow P4).
fn other_prs_doc(engine: &mut Engine, id: &str, other_prs: &str, at: &str) {
    engine.send(&common::flows_add(
        id,
        "acme/demo",
        &json!({"otherPRs": other_prs}),
        at,
    ));
}

/// Plan 3B Review Focus 1: a taken `repoSettings` doc reads #32 again at once, with no probe
/// change (a probe that sees the same lines reads none: the baseline test): `showOnly`, then
/// `follow` again; the start card keeps its PR row, which follows #32.
#[test]
fn a_show_only_doc_then_follow_reads_pr_32_again_at_once() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled(&site);
    let taken_doc = |id: &'static str| {
        move |frame: &Value| {
            started(frame, id)
                && card_row(frame, "acme-demo-22").is_some_and(|row| row["follows"] == 32)
        }
    };
    let before = facts_reads(&fake, 32);

    other_prs_doc(
        &mut engine,
        "1793534400010-repo-settings-a",
        "showOnly",
        "2026-11-01T12:02:00.000Z",
    );
    until_fake(&fake, |fake| facts_reads(fake, 32) > before);
    let showing = engine.until(taken_doc("1793534400010-repo-settings-a"));
    assert_eq!(
        doc(&showing, "1793534400010-repo-settings-a").map(|doc| &doc["note"]),
        Some(&Value::Null)
    );

    let read_once = facts_reads(&fake, 32);
    other_prs_doc(
        &mut engine,
        "1793534400011-repo-settings-b",
        "follow",
        "2026-11-01T12:03:00.000Z",
    );
    until_fake(&fake, |fake| facts_reads(fake, 32) > read_once);
    engine.until(taken_doc("1793534400011-repo-settings-b"));
}

/// A green check rollup.
fn green() -> Value {
    json!({"state": "SUCCESS", "contexts": {"pageInfo": {"hasNextPage": false}, "nodes": [
        {"__typename": "CheckRun", "name": "build", "status": "COMPLETED", "conclusion": "SUCCESS"}
    ]}})
}

/// Past the gate's Yes under `otherPRs: mergeOnly` on acme/demo, with reviewer-b's thread on
/// PR #32 (not the app's: it starts no fix but under `follow`), read past two probes. The
/// thread.
///
/// The Start answers the card once the doc is taken: its Items are the same, so it stays.
fn thread_on_pr_32_past_the_yes(engine: &mut Engine, fake: &FakeGithub) -> String {
    let doc_id = "1793534400010-repo-settings-a";
    other_prs_doc(engine, doc_id, "mergeOnly", "2026-11-01T12:02:00.000Z");
    let plan = engine.until(|frame| started(frame, doc_id) && gate(frame).is_some());
    let thread = fake.add_thread("acme/demo", 32, "reviewer-b").unwrap();
    let before = facts_reads(fake, 32);
    engine.yes(&plan, "1793534400005-answer-g");
    until_fake(fake, |fake| facts_reads(fake, 32) > before);
    engine.two_probes_later();
    thread
}

/// The user's reply to `thread` on PR #32, then reviewer-b's approval of the head, with its
/// checks green and its merge state clean: what makes the PR ready.
fn pr_32_approved(fake: &FakeGithub, thread: &str) {
    fake.reply_thread("acme/demo", 32, thread, "acme-demo")
        .unwrap();
    fake.set_checks("acme/demo", 32, green()).unwrap();
    fake.set_mergeable("acme/demo", 32, "MERGEABLE").unwrap();
    fake.add_review("acme/demo", 32, "reviewer-b", "APPROVED")
        .unwrap();
}

/// The mutations applied that name PR #32 or its thread.
fn writes_on_pr_32(fake: &FakeGithub) -> Vec<String> {
    fake.mutations()
        .iter()
        .filter(|mutation| {
            let variables = mutation["variables"].to_string();
            variables.contains("acme_demo_32")
        })
        .map(|mutation| mutation["operationName"].as_str().unwrap().to_owned())
        .collect()
}

/// `otherPRs: mergeOnly` end to end on the fake (Plan 3B Task 7): reviewer-b's thread on PR #32
/// sends no fix and starts no Worker; the user's reply and the approval resolve it and merge the
/// PR at its head.
#[test]
fn merge_only_on_pr_32_sends_no_fix_and_merges_when_approved() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled(&site);

    let thread = thread_on_pr_32_past_the_yes(&mut engine, &fake);

    let waiting = engine.current();
    assert!(
        led_by(&waiting, "acme-demo-22", "fix sent").is_empty(),
        "{:?}",
        history(&waiting, "acme-demo-22")
    );
    assert_eq!(starts_of(&site, "gh-22"), 0, "no Worker on its branch");
    assert_eq!(writes_on_pr_32(&fake), Vec::<String>::new());

    pr_32_approved(&fake, &thread);
    engine.merge_now("acme-demo-22", "323232323232", "1793534400006-answer-m");

    let done = engine.until(|frame| item(frame, "acme-demo-22")["class"] == "done");
    assert_eq!(
        writes_on_pr_32(&fake),
        ["ResolveReviewThread", "MergePullRequest"]
    );
    let mutations = fake.mutations();
    let merge = mutations
        .iter()
        .find(|mutation| {
            mutation["operationName"] == "MergePullRequest"
                && mutation["variables"]["pullRequestId"] == "PR_acme_demo_32"
        })
        .unwrap();
    assert_eq!(
        merge["variables"]["expectedHeadOid"],
        "3232323232323232323232323232323232323232"
    );
    assert!(history(&done, "acme-demo-22").contains(&"merged".to_owned()));
    assert_eq!(starts_of(&site, "gh-22"), 0);
}

/// `otherPRs: showOnly` end to end on the fake (Plan 3B Task 7): the gate's plan says so; PR
/// #32's thread and approval write nothing and ask nothing; its gates show.
#[test]
fn show_only_on_pr_32_sends_nothing_and_asks_nothing() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled(&site);

    let thread = {
        let doc_id = "1793534400010-flows-a";
        other_prs_doc(&mut engine, doc_id, "showOnly", "2026-11-01T12:02:00.000Z");
        let plan = engine.until(|frame| started(frame, doc_id) && gate(frame).is_some());
        let thread = fake.add_thread("acme/demo", 32, "reviewer-b").unwrap();
        engine.yes(&plan, "1793534400005-answer-g");
        thread
    };
    pr_32_approved(&fake, &thread);

    let shown = engine.until(|frame| item(frame, "acme-demo-22")["pr"]["gates"][1] == "ok");
    engine.two_probes_later();

    assert_eq!(writes_on_pr_32(&fake), Vec::<String>::new());
    let later = engine.current();
    assert_eq!(item(&later, "acme-demo-22")["class"], "in-review");
    assert!(
        led_by(&shown, "acme-demo-22", "fix sent").is_empty(),
        "{:?}",
        history(&shown, "acme-demo-22")
    );
    assert_eq!(starts_of(&site, "gh-22"), 0);
    assert_eq!(
        questions_of(&later, "acme-demo-22"),
        Vec::<String>::new(),
        "no merge question"
    );
}

/// A push moves PR #31's head on its probe line: that PR's facts are read again, no other's,
/// and the board is not read again (the pull is no Item's change).
#[test]
fn a_pushed_head_reads_that_pr_again_and_no_other() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled(&site);
    let board_reads = fake
        .requests()
        .iter()
        .filter(|request| operation(request).as_deref() == Some("ReadIssues"))
        .count();

    fake.push_head("acme/demo", 31, &"ab".repeat(20)).unwrap();
    until_fake(&fake, |fake| facts_reads(fake, 31) == BASELINE_READS + 1);
    engine.two_probes_later();

    assert_eq!(facts_reads(&fake, 31), BASELINE_READS + 1);
    for number in [32, 37] {
        assert_eq!(facts_reads(&fake, number), BASELINE_READS, "PR #{number}");
    }
    let after = fake
        .requests()
        .iter()
        .filter(|request| operation(request).as_deref() == Some("ReadIssues"))
        .count();
    assert_eq!(after, board_reads, "no board change was read");
}

/// Claim D: a check run does not move `updatedAt`, so the rollup on the probe line is the
/// check trigger: a red rollup alone reads the PR again.
#[test]
fn a_red_rollup_alone_reads_the_pr() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled(&site);

    fake.set_checks(
        "acme/demo",
        32,
        json!({"state": "FAILURE", "contexts": {"pageInfo": {"hasNextPage": false}, "nodes": [
            {"__typename": "CheckRun", "name": "build", "status": "COMPLETED",
             "conclusion": "FAILURE"}]}}),
    )
    .unwrap();
    until_fake(&fake, |fake| facts_reads(fake, 32) == BASELINE_READS + 1);
    engine.two_probes_later();

    assert_eq!(facts_reads(&fake, 32), BASELINE_READS + 1);
    for number in [31, 37] {
        assert_eq!(facts_reads(&fake, number), BASELINE_READS, "PR #{number}");
    }
}

/// A base-branch change that makes a PR conflict moves no `updatedAt`, so `mergeable` is on
/// the probe line as a conflict bit: a conflict alone reads the PR again, no other.
#[test]
fn a_conflict_alone_reads_the_pr() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled(&site);

    fake.set_mergeable("acme/demo", 31, "CONFLICTING").unwrap();
    until_fake(&fake, |fake| facts_reads(fake, 31) == BASELINE_READS + 1);
    engine.two_probes_later();

    assert_eq!(facts_reads(&fake, 31), BASELINE_READS + 1);
    for number in [32, 37] {
        assert_eq!(facts_reads(&fake, number), BASELINE_READS, "PR #{number}");
    }
}

/// A budget whose room above the reserve holds fewer reads than are due reads them in turns:
/// some at the probe that saw the pushes, the rest at a later one, each once.
#[test]
fn a_tight_budget_reads_the_prs_in_turns() {
    let site = Site::new();
    let (_engine, fake) = prs_settled(&site);
    // The reserve of 5,000 is 1,000; a facts read costs 2 and a probe's two calls 1 each.
    // The window resets soon, so the probes after the pushes come within seconds, and the
    // reads left at the reserve go once it reset.
    fake.set_reset(FakeResource::Graphql, now_secs() + 15)
        .unwrap();
    fake.set_remaining(FakeResource::Graphql, 1006);
    let before = fake.requests().len();

    for number in FOLLOWED {
        fake.push_head("acme/demo", number, &format!("{number:02}").repeat(20))
            .unwrap();
    }
    until_fake(&fake, |fake| {
        FOLLOWED
            .iter()
            .all(|number| facts_reads(fake, *number) == BASELINE_READS + 1)
    });

    let after: Vec<_> = fake.requests()[before..].to_vec();
    let mut polls: Vec<Vec<String>> = Vec::new();
    for request in &after {
        let Some(name) = operation(request) else {
            continue;
        };
        if name == "ProbeProject" || polls.is_empty() {
            polls.push(Vec::new());
        }
        polls.last_mut().unwrap().push(name);
    }
    let reads: Vec<usize> = polls
        .iter()
        .map(|poll| poll.iter().filter(|name| *name == "PrFacts").count())
        .filter(|reads| *reads > 0)
        .collect();
    assert!(reads.len() >= 2, "in turns: {polls:?}");
    assert!(reads[0] < FOLLOWED.len(), "the first turn: {polls:?}");
    assert_eq!(
        reads.iter().sum::<usize>(),
        FOLLOWED.len(),
        "each once: {polls:?}"
    );
}

/// A probe-born read never spends the reserve: a push the probe sees while a facts read
/// (here 50 points) does not fit above the reserve is not read, probe after probe.
#[test]
fn a_probe_born_read_waits_at_the_reserve() {
    let site = Site::new();
    let dir = site.path("github-prs");
    copy_dir(&testkit::github::prs_fixtures_dir(), &dir);
    let pulls = dir.join("pulls-acme-demo.graphql.json");
    let mut served: Value = serde_json::from_str(&fs::read_to_string(&pulls).unwrap()).unwrap();
    for response in served["responses"].as_array_mut().unwrap() {
        response["body"]["data"]["rateLimit"]["cost"] = json!(50);
    }
    fs::write(&pulls, served.to_string()).unwrap();
    let (_engine, fake) = prs_settled_on(&site, &dir);
    // 40 above the reserve: a probe (2) fits, a facts read (50) does not.
    fake.set_reset(FakeResource::Graphql, now_secs() + 60)
        .unwrap();
    fake.set_remaining(FakeResource::Graphql, 1040);

    let pushed = fake.requests().len();
    fake.push_head("acme/demo", 31, &"ab".repeat(20)).unwrap();
    // Two `ProbePulls` after the push: the first saw it, and its poll read what fit.
    let probes_after = |fake: &FakeGithub| {
        fake.requests()[pushed..]
            .iter()
            .filter(|request| operation(request).as_deref() == Some("ProbePulls"))
            .count()
    };
    until_fake(&fake, |fake| probes_after(fake) >= 2);

    assert_eq!(
        facts_reads(&fake, 31),
        BASELINE_READS,
        "the read waits for the reset"
    );
}

/// The followed PRs of `frame`: each `in-review` Item with a `pr`, by Item, with its number.
fn followed_of(frame: &Value) -> Vec<(String, u64)> {
    frame["state"]["items"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, item)| item["class"] == "in-review" && item["pr"].is_object())
        .map(|(id, item)| (id.clone(), item["pr"]["number"].as_u64().unwrap()))
        .collect()
}

/// The lines of `item` in `frame` that say a read of its PR failed.
fn could_not_read(frame: &Value, item: &str) -> Vec<String> {
    history(frame, item)
        .into_iter()
        .filter(|line| line.starts_with("could not read PR #"))
        .collect()
}

/// The old fixtures serve no PR: each followed PR reads as "could not read PR #<p>", once,
/// and changes nothing else (`workers.e2e.mjs` and `agents.e2e.mjs` stay as they were). A
/// probe that changes nothing commits nothing since user-flow P3 (no stored wake), so the
/// waits read the state as it is (`current_once`), not a new snapshot.
#[test]
fn an_unserved_pr_writes_one_could_not_read_line() {
    let site = Site::new();
    let board = Board::new(&site);
    let (mut engine, settled) = settled(&site, &board);
    let followed = followed_of(&settled);
    assert_ne!(followed, Vec::new(), "the old board has an Item in review");

    let read = engine.current_once(|frame| {
        followed
            .iter()
            .all(|(item, _)| !could_not_read(frame, item).is_empty())
    });
    let later = engine.two_probes_later();

    for (id, number) in &followed {
        let lines = could_not_read(&later, id);
        assert_eq!(lines.len(), 1, "{id}: {lines:?}");
        assert!(
            lines[0].starts_with(&format!("could not read PR #{number}: ")),
            "{lines:?}"
        );
        let (was, now) = (item(&settled, id), item(&read, id));
        for field in ["class", "pr", "next", "worker"] {
            assert_eq!(now[field], was[field], "{id} {field}");
        }
    }
}

/// A `ProbePulls` that fails is logged and its PR lines kept from the last probe: the board
/// probe beside it still sees a card's move, and its change lands.
#[test]
fn a_failed_pull_probe_keeps_the_board_probe() {
    let site = Site::new();
    let board = Board::new(&site);
    let (mut engine, settled) = settled(&site, &board);
    let followed = followed_of(&settled);
    assert_ne!(followed, Vec::new(), "the old board has an Item in review");
    engine.current_once(|frame| {
        followed
            .iter()
            .all(|(item, _)| !could_not_read(frame, item).is_empty())
    });
    let pulls = || {
        board
            .fake
            .requests()
            .iter()
            .filter(|request| operation(request).as_deref() == Some("ProbePulls"))
            .count()
    };
    let pulls_before = pulls();
    for _ in 0..3 {
        board.fake.next_status_on(
            "ProbePulls",
            200,
            json!({"errors": [{"message": "Something went wrong"}]}).to_string(),
        );
    }

    board.fake.set_status("acme/demo#17", "Done").unwrap();
    let after = engine.until(|frame| item(frame, ASKING)["class"] == "done");

    assert!(pulls() > pulls_before, "the PR lines were probed");
    assert_eq!(item(&after, ASKING)["class"], "done", "the change landed");
    for (id, _) in &followed {
        assert_eq!(could_not_read(&after, id).len(), 1, "{id}: no read again");
    }
}

/// Whether a `ProbePulls` request asked for acme/demo's PR `number` (its `p<n>` alias).
fn pull_probed(fake: &FakeGithub, number: u32) -> bool {
    fake.requests().iter().any(|request| {
        operation(request).as_deref() == Some("ProbePulls")
            && request.body.as_ref().is_some_and(|body| {
                body["variables"]["name"] == "demo"
                    && body["variables"][format!("p{number}")] == number
            })
    })
}

/// A request-born Item (`req-<k>`, no issue) in review with a PR is followed as a board
/// Item is: its PR's line is probed and its facts are read.
#[test]
fn a_request_items_pr_is_followed() {
    let site = Site::new();
    let (engine, fake) = prs_settled(&site);
    drop(engine);
    let mut file = stored(&site);
    let mut request = file["hud"]["items"]["acme-demo-21"].clone();
    request["n"] = json!("req-1");
    request["source"] = json!("hud");
    request["title"] = json!("Requested from the HUD");
    request["class"] = json!("in-review");
    request["worker"] = Value::Null;
    request["pr"] = json!({"number": 36, "review": null, "gates": ["na", "na", "na", "na"]});
    file["hud"]["items"]["acme-demo-req-1"] = request;
    fs::write(site.path("data/store.json"), file.to_string()).unwrap();

    let _engine = in_process::serve(&site, &fake);

    until_fake(&fake, |fake| {
        facts_reads(fake, 36) >= 1 && pull_probed(fake, 36)
    });
}

/// Plan 3A Task 6: the baseline's read of the fake's PR #31 lands on acme/demo#21: its
/// review, its gate words and whose move it is, and the head (engine-only: the HUD has no
/// type for it) in the store.
#[test]
fn the_fakes_pr_31_shows_its_gates_on_the_item() {
    let site = Site::new();
    let (mut engine, _fake) = prs_settled(&site);

    let read = engine.current_once(|frame| item(frame, "acme-demo-21")["pr"]["wait"].is_object());

    let pr = &item(&read, "acme-demo-21")["pr"];
    assert_eq!(pr["number"], 31);
    let gates: Vec<&str> = pr["gates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|word| word.as_str().unwrap())
        .collect();
    assert_eq!(gates.len(), 4, "{pr}");
    assert_eq!(gates[0], "ok", "MERGEABLE: {pr}");
    assert!(!pr["wait"]["text"].as_str().unwrap().is_empty(), "{pr}");
    assert!(pr.get("fork").is_none(), "not a fork: {pr}");
    let stored = stored(&site);
    assert_eq!(
        stored["hud"]["items"]["acme-demo-21"]["pr"]["head"],
        "3131313131313131313131313131313131313131"
    );
}

/// Plan 3A Task 10: past the gate's Yes, PR #31's Copilot thread, which the token's account
/// answered last, is resolved, then Copilot is asked to review again by its bot id, in that
/// order; the lines name the thread, and the PR is read again after the writes.
#[test]
fn the_fake_records_the_resolve_then_the_copilot_request() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled(&site);
    let plan = engine.current();

    engine.yes(&plan, "1793534400005-answer-g");
    let done = engine.until(|frame| {
        item(frame, "acme-demo-21")["history"]
            .as_object()
            .is_some_and(|lines| {
                lines
                    .values()
                    .any(|line| line == "asked Copilot to review again")
            })
    });

    assert_eq!(
        mutation_names(&fake),
        ["ResolveReviewThread", "RequestReviews"]
    );
    let mutations = fake.mutations();
    assert_eq!(mutations[0]["variables"]["threadId"], "PRRT_acme_demo_31_1");
    assert_eq!(
        mutations[1]["variables"]["pullRequestId"],
        "PR_acme_demo_31"
    );
    assert_eq!(
        mutations[1]["variables"]["botIds"],
        json!(["BOT_copilot_pull_request_reviewer"])
    );
    assert_eq!(mutations[1]["variables"]["userIds"], json!([]));
    let lines: Vec<&Value> = item(&done, "acme-demo-21")["history"]
        .as_object()
        .unwrap()
        .values()
        .collect();
    assert!(
        lines
            .iter()
            .any(|line| *line == "resolved 1 agreed threads: PRRT_acme_demo_31_1"),
        "{lines:?}"
    );
    // The Yes's read, then the read after the writes.
    until_fake(&fake, |fake| facts_reads(fake, 31) >= BASELINE_READS + 2);
    engine.two_probes_later();
    let names = mutation_names(&fake);
    assert_eq!(names[..2], ["ResolveReviewThread", "RequestReviews"]);
    assert_eq!(
        names
            .iter()
            .filter(|name| *name == "ResolveReviewThread")
            .count(),
        1,
        "a resolved thread is not resolved again: {names:?}"
    );
}

/// The history lines of Item `id` in `frame` led by `lead`.
fn led_by(frame: &Value, id: &str, lead: &str) -> Vec<String> {
    history(frame, id)
        .into_iter()
        .filter(|line| line.starts_with(lead))
        .collect()
}

/// U18 (Review Focus 2): under the write guard a person's thread on PR #31 is one "would
/// send fix" line over the Yes's read and two probes after it: no Worker starts on the
/// branch, no "fix sent" line, nothing written.
#[test]
fn under_the_guard_a_thread_on_pr_31_writes_one_would_send_fix_line_over_two_polls() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled_with(&site, &testkit::github::prs_fixtures_dir(), true);
    fake.add_thread("acme/demo", 31, "reviewer-b").unwrap();
    let plan = engine.current();

    engine.yes(&plan, "1793534400005-answer-g");
    engine.until(|frame| {
        !led_by(
            frame,
            "acme-demo-21",
            "would send fix: review @ 313131313131",
        )
        .is_empty()
    });
    engine.two_probes_later();
    let later = engine.two_probes_later();

    assert_eq!(
        led_by(&later, "acme-demo-21", "would send fix: ").len(),
        1,
        "{:?}",
        history(&later, "acme-demo-21")
    );
    assert_eq!(
        led_by(&later, "acme-demo-21", "fix sent: "),
        Vec::<String>::new()
    );
    assert!(item(&later, "acme-demo-21")["worker"].is_null());
    assert_eq!(fake.mutations(), Vec::<Value>::new());
    assert!(
        site.calls().iter().all(|call| call["argv"]
            .as_array()
            .is_none_or(|argv| !argv.iter().any(|arg| arg == "--bg"))),
        "no --bg"
    );
}

/// U18 (Review Focus 2): under `--write-guard` each mutation the client held is one log
/// line, and each is one "would …" history line of a GitHub write (the Worker's steps,
/// "would start", "would send fix" and "would message", hold no mutation): past the Yes,
/// PR #31's resolve and its Copilot request.
#[test]
fn under_the_guard_the_held_log_lines_are_one_per_would_line() {
    let site = Site::new();
    let fake = prs_fake_on(&testkit::github::prs_fixtures_dir());
    let mut engine = Engine::serve_with(&site, &fake, &["--write-guard"]);
    engine.start(START_ID);
    let settled = engine.settled(START_ID);

    engine.yes(&settled, "1793534400005-answer-g");
    engine.until(|frame| {
        history(frame, "acme-demo-21").contains(&"would ask Copilot to review again".to_owned())
    });
    // The read after the Yes's settles, and nothing more is held.
    thread::sleep(Duration::from_secs(3));
    let now = engine.current();

    let worker_steps = ["would start ", "would send fix: ", "would message "];
    let would: usize = now["state"]["items"]
        .as_object()
        .unwrap()
        .keys()
        .map(|id| {
            history(&now, id)
                .iter()
                .filter(|line| line.starts_with("would "))
                .filter(|line| !worker_steps.iter().any(|lead| line.starts_with(lead)))
                .count()
        })
        .sum();
    let logged =
        engine.logged_count(|line| line.contains("write guard: the mutation was not sent"));
    assert!(would >= 2, "the resolve and the Copilot request: {would}");
    assert_eq!(logged, would);
    assert_eq!(fake.mutations(), Vec::<Value>::new());
    assert_eq!(
        engine.logged_count(|line| line.contains("a rule handed a Worker's work")),
        0,
        "no rule handed a Worker's work under the guard"
    );
}

/// Two reads of PR #31 before the first `Resolved` lands: each sees no "resolved" line yet, and
/// the thread is resolved, and Copilot asked, once. A repository's settings doc right after the
/// Yes asks the second read.
#[test]
fn two_reads_before_the_resolve_lands_write_once() {
    let site = Site::new();
    let fake = prs_fake_on(&testkit::github::prs_fixtures_dir());
    let mut engine = in_process::serve(&site, &fake);
    engine.start(START_ID);
    let settled = engine.settled(START_ID);

    engine.yes(&settled, "1793534400005-answer-g");
    other_prs_doc(
        &mut engine,
        "1793534400010-repo-settings-a",
        "follow",
        "2026-11-01T12:02:00.000Z",
    );

    engine.until(|frame| {
        history(frame, "acme-demo-21").contains(&"asked Copilot to review again".to_owned())
    });
    engine.two_probes_later();
    let names = mutation_names(&fake);
    let count = |name: &str| names.iter().filter(|written| *written == name).count();
    assert_eq!(count("ResolveReviewThread"), 1, "{names:?}");
    assert_eq!(count("RequestReviews"), 1, "{names:?}");
}

/// The `MergePullRequest` requests the fake was sent (applied or not).
fn merges_sent(fake: &FakeGithub) -> usize {
    fake.requests()
        .iter()
        .filter(|request| operation(request).as_deref() == Some("MergePullRequest"))
        .count()
}

/// GitHub computes mergeability lazily, so `UNKNOWN` right after a push is the normal case, and
/// its settling moves neither the probe's line nor `updatedAt`: past the Yes, PR #31 read at
/// `UNKNOWN` writes its thread's steps and merges nothing, and with no other change on the PR
/// the next poll reads it again and merges it once it reads `MERGEABLE`.
#[test]
fn a_read_at_unknown_is_read_again_and_merges_once_it_settles() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled(&site);
    let plan = engine.current();
    fake.set_mergeable("acme/demo", 31, "UNKNOWN").unwrap();

    engine.yes(&plan, "1793534400005-answer-g");
    engine.until(|frame| {
        history(frame, "acme-demo-21").contains(&"asked Copilot to review again".to_owned())
    });
    // What the writes' own `updatedAt` moves read has landed.
    engine.two_probes_later();
    assert_eq!(merges_sent(&fake), 0, "UNKNOWN is never ready");
    let reads = facts_reads(&fake, 31);
    until_fake(&fake, |fake| facts_reads(fake, 31) > reads);

    fake.set_mergeable("acme/demo", 31, "MERGEABLE").unwrap();
    engine.merge_now("acme-demo-21", "313131313131", "1793534400006-answer-m");
    let done = engine.until(|frame| item(frame, "acme-demo-21")["class"] == "done");

    assert_eq!(merges_sent(&fake), 1);
    assert!(
        history(&done, "acme-demo-21").contains(&"merged".to_owned()),
        "{:?}",
        history(&done, "acme-demo-21")
    );
    // A settled PR is read no more for it: only #31 was at `UNKNOWN`.
    let other = facts_reads(&fake, 37);
    engine.two_probes_later();
    assert_eq!(facts_reads(&fake, 37), other, "PR #37 never read UNKNOWN");
}

/// As [`a_read_at_unknown_is_read_again_and_merges_once_it_settles`], for the re-request: a stale
/// approver is asked only of a PR the merge would take, so a read at `UNKNOWN` asks no one, and
/// with no other change the next poll's read asks them once it reads `MERGEABLE`.
#[test]
fn a_read_at_unknown_is_read_again_and_re_requests_once_it_settles() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled(&site);
    let plan = engine.current();
    fake.push_head("acme/demo", 31, &"ab".repeat(20)).unwrap();
    fake.set_mergeable("acme/demo", 31, "UNKNOWN").unwrap();

    engine.yes(&plan, "1793534400005-answer-g");
    engine.until(|frame| {
        history(frame, "acme-demo-21").contains(&"asked Copilot to review again".to_owned())
    });
    engine.two_probes_later();
    let line = "re-requested reviewer-a @ abababababab".to_owned();
    assert!(!history(&engine.current(), "acme-demo-21").contains(&line));

    fake.set_mergeable("acme/demo", 31, "MERGEABLE").unwrap();
    engine.until(|frame| history(frame, "acme-demo-21").contains(&line));

    let asked: Vec<Value> = fake
        .mutations()
        .into_iter()
        .filter(|mutation| mutation["operationName"] == "RequestReviews")
        .filter(|mutation| mutation["variables"]["userIds"] != json!([]))
        .collect();
    assert_eq!(asked.len(), 1, "{:?}", mutation_names(&fake));
    assert_eq!(merges_sent(&fake), 0, "the stale approval holds it");
}

/// Plan 3A Task 12: past the gate's Yes, once its Copilot thread is resolved, PR #31 is
/// ready on its head (G1 to G3 pass, no design): the poll's merge job reads it again and
/// merges it with `expectedHeadOid` at that head by the default Setup's `squash`; the
/// `MERGED` read then makes the Item `done`.
#[test]
fn the_fake_merges_pr_31_at_its_head() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled(&site);
    let plan = engine.current();

    engine.yes(&plan, "1793534400005-answer-g");
    engine.merge_now("acme-demo-21", "313131313131", "1793534400006-answer-m");
    let done = engine.until(|frame| item(frame, "acme-demo-21")["class"] == "done");

    let mutations = fake.mutations();
    let merges: Vec<&Value> = mutations
        .iter()
        .filter(|mutation| mutation["operationName"] == "MergePullRequest")
        .collect();
    assert_eq!(merges.len(), 1, "{:?}", mutation_names(&fake));
    assert_eq!(merges[0]["variables"]["pullRequestId"], "PR_acme_demo_31");
    assert_eq!(
        merges[0]["variables"]["expectedHeadOid"],
        "3131313131313131313131313131313131313131"
    );
    assert_eq!(merges[0]["variables"]["mergeMethod"], "SQUASH");
    let lines: Vec<&Value> = item(&done, "acme-demo-21")["history"]
        .as_object()
        .unwrap()
        .values()
        .collect();
    assert!(lines.iter().any(|line| *line == "merged"), "{lines:?}");
    assert!(
        lines
            .iter()
            .all(|line| !line.as_str().unwrap().starts_with("merge refused")),
        "{lines:?}"
    );
}

/// Review Focus 1: a push between the merge job's read and its call. The first
/// `MergePullRequest` is held back by a secondary limit; the head moves meanwhile; the call
/// sat out the limit goes with the previous `expectedHeadOid`, and GitHub refuses it: one
/// "merge refused @ <head12>: <reason>" line, no merge, no loop (the new head's approval is
/// stale, so nothing merges it).
#[test]
fn a_push_between_read_and_merge_is_refused_once() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled(&site);
    let plan = engine.current();
    fake.next_secondary_limit_on("MergePullRequest", Some(3));

    engine.yes(&plan, "1793534400005-answer-g");
    engine.merge_now("acme-demo-21", "313131313131", "1793534400006-answer-m");
    until_fake(&fake, |fake| merges_sent(fake) >= 1);
    fake.push_head("acme/demo", 31, &"41".repeat(20)).unwrap();
    let line =
        "merge refused @ 313131313131: Head branch was modified. Review and try the merge again.";
    let refused = engine.until(|frame| {
        item(frame, "acme-demo-21")["history"]
            .as_object()
            .is_some_and(|lines| lines.values().any(|written| written == line))
    });

    assert_eq!(item(&refused, "acme-demo-21")["class"], "in-review");
    engine.two_probes_later();
    let after = engine.two_probes_later();
    assert!(
        mutation_names(&fake)
            .iter()
            .all(|name| name != "MergePullRequest"),
        "{:?}",
        mutation_names(&fake)
    );
    assert_eq!(merges_sent(&fake), 2, "the limited try and the refused one");
    let lines = item(&after, "acme-demo-21")["history"]
        .as_object()
        .unwrap()
        .values()
        .filter(|written| written.as_str().unwrap().starts_with("merge refused"))
        .count();
    assert_eq!(lines, 1);
}

// Plan 3A Task 13: after the merge.

/// As [`prs_settled`], with a Setup that has a board (done word "Done").
fn prs_board_settled(site: &Site) -> (Engine, FakeGithub) {
    let fake = common::fake_of(&testkit::github::prs_fixtures_dir());
    for resource in [
        FakeResource::Core,
        FakeResource::Graphql,
        FakeResource::Search,
    ] {
        fake.set_reset(resource, now_secs() + 120).unwrap();
    }
    let mut engine = in_process::serve(site, &fake);
    engine.set_up_board();
    engine.start(START_ID);
    engine.settled(START_ID);
    until_fake(&fake, |fake| {
        FOLLOWED
            .iter()
            .all(|number| facts_reads(fake, *number) >= BASELINE_READS)
    });
    (engine, fake)
}

/// The `MoveStatus` mutations GitHub applied.
fn moves_applied(fake: &FakeGithub) -> usize {
    mutation_names(fake)
        .iter()
        .filter(|name| *name == "MoveStatus")
        .count()
}

/// Review Focus 2: the board reads the issue done around the merge (GitHub closes it; here
/// its card is set to Done as the merge lands), whichever lands first: the `MERGED` read
/// still moves the card once, and the Item is `done`.
#[test]
fn the_done_row_before_the_merged_read_still_moves_the_card() {
    let site = Site::new();
    let (mut engine, fake) = prs_board_settled(&site);
    let plan = engine.current();

    engine.yes(&plan, "1793534400005-answer-g");
    engine.merge_now("acme-demo-21", "313131313131", "1793534400006-answer-m");
    until_fake(&fake, |fake| merges_sent(fake) >= 1);
    fake.set_status("acme/demo#21", "Done").unwrap();
    let moved =
        engine.until(|frame| history(frame, "acme-demo-21").contains(&"moved to Done".to_owned()));

    assert_eq!(item(&moved, "acme-demo-21")["class"], "done");
    let after = engine.two_probes_later();
    assert_eq!(moves_applied(&fake), 1, "{:?}", mutation_names(&fake));
    let lines = history(&after, "acme-demo-21");
    assert_eq!(lines.iter().filter(|line| *line == "merged").count(), 1);
    assert_eq!(
        lines.iter().filter(|line| *line == "moved to Done").count(),
        1,
        "{lines:?}"
    );
}

/// Review Focus 2: the engine stops after the merge's follow-up commit and before its card
/// move landed (the move held back by a secondary limit). The resumed Run sends the move
/// once: one `MoveStatus` to Done, one line.
#[test]
fn a_restart_after_the_merge_follows_up_once() {
    let site = Site::new();
    let (mut engine, fake) = prs_board_settled(&site);
    let plan = engine.current();
    fake.next_secondary_limit_on("MoveStatus", Some(60));

    engine.yes(&plan, "1793534400005-answer-g");
    engine.merge_now("acme-demo-21", "313131313131", "1793534400006-answer-m");
    engine.until(|frame| item(frame, "acme-demo-21")["class"] == "done");
    until_fake(&fake, |fake| {
        fake.requests()
            .iter()
            .any(|request| operation(request).as_deref() == Some("MoveStatus"))
    });
    drop(engine);
    assert_eq!(moves_applied(&fake), 0, "the held move never landed");

    let mut engine = in_process::serve_with_setup(&site, &fake, &common::board_setup());
    let moved = engine
        .current_once(|frame| history(frame, "acme-demo-21").contains(&"moved to Done".to_owned()));

    assert_eq!(moves_applied(&fake), 1, "{:?}", mutation_names(&fake));
    assert_eq!(item(&moved, "acme-demo-21")["class"], "done");
    let lines = history(&moved, "acme-demo-21");
    assert_eq!(lines.iter().filter(|line| *line == "merged").count(), 1);
    assert_eq!(merges_sent(&fake), 1, "merged once");
}

// Plan 3A Task 14: umbrellas.

/// The `fixtures/github-prs/` folder copied into `site` with #21 (PR #31's issue) a third
/// child of the umbrella #23, whose other two children others closed: the Run's merge of #31
/// closes its last open child.
fn umbrella_fixtures(site: &Site) -> PathBuf {
    let dir = site.path("github-umbrella");
    copy_dir(&testkit::github::prs_fixtures_dir(), &dir);
    let file = dir.join("issues-acme-demo.graphql.json");
    let mut issues: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    let repository = &mut issues["responses"][0]["body"]["data"]["repository"];
    let umbrella = &mut repository["i23"];
    umbrella["subIssues"]["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"number": 21, "repository": {"nameWithOwner": "acme/demo"}}));
    umbrella["subIssuesSummary"] = json!({"total": 3, "completed": 2, "percentCompleted": 66});
    repository["i21"]["parent"] =
        json!({"number": 23, "url": "https://github.com/acme/demo/issues/23"});
    fs::write(&file, serde_json::to_string_pretty(&issues).unwrap()).unwrap();
    dir
}

/// The mutations named `name` GitHub applied.
fn applied(fake: &FakeGithub, name: &str) -> Vec<Value> {
    fake.mutations()
        .into_iter()
        .filter(|mutation| mutation["operationName"] == name)
        .collect()
}

/// Past the gate's Yes the app merges PR #31, which closes #21, the umbrella #23's last open
/// child: the umbrella's children are read, it gets one comment with a line per child (PR and
/// merge date, or "closed without a PR") and is closed, its line "closed umbrella #23", once.
#[test]
fn umbrella_23_closes_after_child_21_merges_on_the_fake() {
    let site = Site::new();
    let dir = umbrella_fixtures(&site);
    let (mut engine, fake) = prs_settled_on(&site, &dir);
    let plan = engine.current();
    assert_eq!(item(&plan, "acme-demo-23")["class"], "umbrella");

    engine.yes(&plan, "1793534400005-answer-g");
    engine.merge_now("acme-demo-21", "313131313131", "1793534400006-answer-m");
    let closed = engine
        .until(|frame| history(frame, "acme-demo-23").contains(&"closed umbrella #23".to_owned()));

    assert_eq!(item(&closed, "acme-demo-23")["class"], "done");
    let comments = applied(&fake, "AddComment");
    assert_eq!(comments.len(), 1, "{:?}", mutation_names(&fake));
    let body = comments[0]["variables"]["body"].as_str().unwrap();
    let lines: Vec<&str> = body.lines().collect();
    assert_eq!(lines.len(), 3, "{body}");
    assert!(
        lines
            .iter()
            .any(|line| line
                .starts_with("acme/demo#21: https://github.com/acme/demo/pull/31, merged ")),
        "{body}"
    );
    assert_eq!(applied(&fake, "CloseIssue").len(), 1);
    assert!(
        closed["state"]["questions"]
            .as_object()
            .unwrap()
            .values()
            .all(|question| question["question"] != "Close umbrella #23?"),
        "this Run merged a child: no confirm"
    );

    let after = engine.two_probes_later();
    assert_eq!(applied(&fake, "AddComment").len(), 1, "once");
    assert_eq!(
        history(&after, "acme-demo-23")
            .iter()
            .filter(|line| *line == "closed umbrella #23")
            .count(),
        1
    );
}

// Plan 3B Task 5: the Run without end (U7), later gates (Ruling 3B-P6), and the actor's
// re-settle on a taken doc that changed no state. On the recorded board the `todo` rows are
// acme/demo#17 and acme/api#5 (the others are blocked, chained, resumed or umbrellas), and
// #19 is `in-review` on a PR, a row for a later card whatever the batch's rule for new Items
// (spec §7, Ruling R1 of P4: the repository's `prGate: auto` went).

/// The closed acme/demo#10 alone on the board: every Item `done`.
const DONE_CARD: &str = "PVTI_acme7_10";

/// The In Progress acme/demo#22 on its draft PR #44: a `resume` Item, whose row starts no Worker.
const RESUME_CARD: &str = "PVTI_acme7_22";

/// A batch on a board whose every Item is `done`, past its first Start with no Worker. No start
/// card is empty (P3 Task 4b), so the batch asks none and goes on polling; the first Start
/// answers the card #22 asks when it comes in as a `resume` row, which starts no Worker (Ruling
/// R37). (Before Task 4b the empty card was asked and its Yes was the first Start.)
fn every_item_done(site: &Site, board: &Board) -> Engine {
    board.keep_only(&[DONE_CARD]);
    let mut engine = in_process::serve(site, &board.fake);
    engine.start(START_ID);
    let open = engine.until(|frame| {
        batch(frame)["state"] == "open"
            && started(frame, START_ID)
            && item(frame, "acme-demo-10")["class"] == "done"
    });
    let polled = engine.probed_after(&open);
    assert!(gate(&polled).is_none(), "no empty card: {polled}");
    assert_eq!(batch(&polled)["state"], "open");

    board.keep_only(&[DONE_CARD, RESUME_CARD]);
    let asked = engine.until(|frame| gate(frame).is_some());
    assert_eq!(card_items(gate(&asked).unwrap()), ["acme-demo-22"]);
    assert_eq!(card_row(&asked, "acme-demo-22").unwrap()["resumes"], true);
    engine.yes(&asked, "1793534400010-answer-y");
    engine.until(|frame| started(frame, "1793534400010-answer-y"));
    engine
}

/// Sends the `batchSettings` doc `id` setting batch b1's rule for new Items: `gate` asks a later
/// start card (`ask`), `auto` starts them (`start`); reads up to its take.
fn new_items(engine: &mut Engine, id: &str, gating: &str) -> Value {
    // P3 Task 4a: the batch's rule decides (`ask` a later start card, or `start`).
    let rule = if gating == "gate" { "ask" } else { "start" };
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "batchSettings", "batch": "b1", "newItems": rule,
        "close": false, "at": "2026-11-01T12:11:00.000Z", "doneAt": null, "note": null}}));
    engine.until(|frame| batch(frame)["newItems"] == rule)
}

/// The open later gate of `frame` (a `run-<k>` `confirm` with the later gate's question):
/// its id and the Items it lists.
fn later_gate(frame: &Value) -> Option<(String, Vec<String>)> {
    frame["state"]["questions"]
        .as_object()?
        .iter()
        .filter(|(id, question)| {
            id.starts_with("b1-") && question["kind"] == "start" && id.as_str() != GATE
        })
        .max_by_key(|(id, _)| id.rsplit_once('-').and_then(|(_, k)| k.parse::<u64>().ok()))
        .map(|(id, question)| (id.clone(), card_items(question)))
}

/// The `--bg` calls of `site` that name the Worker `name`.
fn starts_of(site: &Site, name: &str) -> usize {
    site.bg_calls()
        .iter()
        .filter(|call| {
            call["argv"]
                .as_array()
                .unwrap()
                .iter()
                .any(|arg| arg == name)
        })
        .count()
}

/// U7: a Run whose every Item is `done` goes on polling; an Item that comes into Todo is
/// rated and, under the batch's `newItems: start` (the test batch's rule), started with no
/// card; the batch never stops. The PR row #19 waits for a later card (spec §7, Ruling R1 of
/// P4), which lists no `todo` Item.
#[test]
fn a_run_with_every_item_done_keeps_polling_and_starts_a_new_item() {
    let site = Site::new();
    gh_17_waits_on_a_question(&site);
    let board = Board::new(&site);
    let mut engine = every_item_done(&site, &board);
    assert_eq!(site.bg_calls(), Vec::<Value>::new());

    board.restore();
    let started_17 = engine.until(|frame| {
        item(frame, "acme-demo-17")["worker"]["id"].is_string()
            && item(frame, "acme-demo-17")["worker"]["state"] == "working"
    });

    assert_eq!(batch(&started_17)["state"], "open");
    assert_eq!(item(&started_17, "acme-demo-17")["class"], "todo");
    assert!(
        item(&started_17, "acme-demo-17")["tier"].is_string(),
        "rated"
    );
    assert_eq!(starts_of(&site, "gh-17"), 1);
    let later = engine.until(|frame| later_gate(frame).is_some());
    let (_, listed) = later_gate(&later).unwrap();
    assert!(
        !listed.iter().any(|id| item(&later, id)["class"] == "todo"),
        "no todo row waits under newItems: start: {listed:?}"
    );
    assert!(listed.contains(&"acme-demo-19".to_owned()), "{listed:?}");
}

// User flow MVP Task 5 (spec §9.1, §10 rule 3): the engine claims an issue before its first
// start. On the recorded board the gate's Yes starts acme/demo#17, which has no assignee, and
// acme/api#5, assigned to the fake's viewer `acme-demo`.

/// The served acme/demo#17 assigned to the fake's viewer, as the other Items are.
fn assign_17(board: &Board) {
    board.change_issues(|served| {
        served["responses"][0]["body"]["data"]["repository"]["i17"]["assignees"]["nodes"] =
            json!([{"login": "acme-demo"}]);
    });
}

/// A Run of `board` (with the board Setup when `on_board`) past its baseline probe and its
/// gate's Yes, up to the snapshot whose acme-demo-17 holds a claim line: that snapshot.
/// Worker gh-17's turn ends on a Question, which waits for the user, so nothing follows its
/// start: the default turn has no result line, and its one CONTINUE resume (a `--bg` call that
/// names gh-17) would count in [`starts_of`] once a loaded test reads on after it.
fn gh_17_waits_on_a_question(site: &Site) {
    site.worker_as(
        "gh-17",
        Some(&json!({"turns": [{"delayMs": 200, "text": "QUESTION: Which schema?"}]})),
    );
}

fn claimed_17(site: &Site, board: &Board, on_board: bool) -> (Engine, Value) {
    gh_17_waits_on_a_question(site);
    let mut engine = in_process::serve(site, &board.fake);
    if on_board {
        engine.set_up_board();
    }
    engine.start(START_ID);
    let settled = engine.settled(START_ID);
    // Past the baseline probe: the claim's writes come after it, as a later probe's diff.
    let probed = engine.probed_after(&settled);
    engine.yes(&probed, "1793534400010-answer-y");
    let claimed = engine.until(|frame| {
        item(frame, "acme-demo-17")["history"]
            .as_object()
            .is_some_and(|lines| {
                lines.values().any(|line| {
                    let line = line.as_str().unwrap_or_default();
                    line.starts_with("assigned ")
                        || line.starts_with("already assigned to ")
                        || line.starts_with("could not assign ")
                })
            })
    });
    (engine, claimed)
}

/// The `MoveStatus` mutations applied to the card `card`.
fn moves_of(fake: &FakeGithub, card: &str) -> usize {
    applied(fake, "MoveStatus")
        .iter()
        .filter(|mutation| mutation["variables"]["itemId"] == card)
        .count()
}

#[test]
fn the_claim_assigns_and_moves_the_card_once() {
    let site = Site::new();
    let board = Board::new(&site);

    let (mut engine, _) = claimed_17(&site, &board, true);
    let moved = engine
        .until(|frame| history(frame, "acme-demo-17").contains(&"moved to In Progress".to_owned()));

    let lines = history(&moved, "acme-demo-17");
    assert!(
        lines.contains(&"assigned acme-demo".to_owned()),
        "{lines:?}"
    );
    let assigns = applied(&board.fake, "AddAssignees");
    assert_eq!(assigns.len(), 1, "{:?}", mutation_names(&board.fake));
    assert_eq!(assigns[0]["variables"]["assignableId"], "I_acme_demo_17");
    assert_eq!(
        assigns[0]["variables"]["assigneeIds"],
        json!(["U_acme-demo"])
    );
    assert_eq!(moves_of(&board.fake, "PVTI_acme7_17"), 1);
    let read_issues = board.sent("ReadIssues");
    let after = engine.settled_after_change();
    let after = engine.probed_after(&after);

    assert_eq!(
        board.sent("ReadIssues"),
        read_issues,
        "the claim's own writes wake no change"
    );
    assert_eq!(applied(&board.fake, "AddAssignees").len(), 1);
    assert_eq!(moves_of(&board.fake, "PVTI_acme7_17"), 1);
    assert_eq!(item(&after, "acme-demo-17")["class"], "todo");
    let lines = history(&after, "acme-demo-17");
    assert_eq!(
        lines
            .iter()
            .filter(|line| *line == "assigned acme-demo")
            .count(),
        1,
        "{lines:?}"
    );
}

/// Issue #44: a claim on a Setup with no Board words says why its card did not move; once the
/// Board words come (a `repoSetup` doc), the board is read again and the card moved to the
/// in-progress word, once, with one line that names the catch-up.
#[test]
fn new_board_words_catch_up_the_card_the_claim_missed() {
    let site = Site::new();
    let board = Board::new(&site);

    let (mut engine, claimed) = claimed_17(&site, &board, false);

    let lines = history(&claimed, "acme-demo-17");
    assert!(
        lines.contains(&"card not moved: the Setup has no Board words".to_owned()),
        "{lines:?}"
    );
    assert_eq!(moves_of(&board.fake, "PVTI_acme7_17"), 0);
    let id = "1793534400020-repoSetup-b";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "repoSetup", "repo": "acme/demo",
        "rows": {"board": common::board_setup()["board"]},
        "at": "2026-11-01T12:09:00.000Z", "doneAt": null, "note": null}}));
    let caught = "card moved to In Progress: missed at the claim".to_owned();
    let moved = engine.until(|frame| history(frame, "acme-demo-17").contains(&caught));

    assert_eq!(moves_of(&board.fake, "PVTI_acme7_17"), 1);
    let after = engine.settled_after_change();
    let after = engine.probed_after(&after);
    assert_eq!(moves_of(&board.fake, "PVTI_acme7_17"), 1, "once");
    let lines = history(&after, "acme-demo-17");
    assert_eq!(
        lines.iter().filter(|line| **line == caught).count(),
        1,
        "{lines:?}"
    );
    assert_eq!(item(&moved, "acme-demo-17")["class"], "todo");
}

#[test]
fn a_user_who_is_assigned_is_not_assigned_again() {
    let site = Site::new();
    let board = Board::new(&site);
    assign_17(&board);

    let (_engine, claimed) = claimed_17(&site, &board, false);

    let lines = history(&claimed, "acme-demo-17");
    assert!(
        lines.contains(&"already assigned to acme-demo".to_owned()),
        "{lines:?}"
    );
    assert_eq!(
        applied(&board.fake, "AddAssignees").len(),
        0,
        "{:?}",
        mutation_names(&board.fake)
    );
}

/// Issue #12: acme/demo#17 is another person's (`ann`'s): its claim adds no one and moves no
/// card, its start goes on, and the claim card asks; its Yes adds the user beside `ann` (never
/// removing her) and moves the card, once.
#[test]
fn a_claim_of_another_persons_issue_asks_first() {
    let site = Site::new();
    let board = Board::new(&site);
    board.change_issues(|served| {
        served["responses"][0]["body"]["data"]["repository"]["i17"]["assignees"]["nodes"] =
            json!([{"login": "ann"}]);
    });
    gh_17_waits_on_a_question(&site);
    let mut engine = in_process::serve(&site, &board.fake);
    engine.set_up_board();
    engine.start(START_ID);
    let settled = engine.settled(START_ID);
    let probed = engine.probed_after(&settled);
    engine.yes(&probed, "1793534400010-answer-y");
    let card = "claim-acme-demo-17-1";
    let asked = engine.until(|frame| frame["state"]["questions"][card].is_object());

    assert!(
        history(&asked, "acme-demo-17")
            .contains(&"asks before assigning acme-demo: assigned to ann".to_owned()),
        "{:?}",
        history(&asked, "acme-demo-17")
    );
    assert_eq!(
        asked["state"]["questions"][card]["question"],
        "#17 is assigned to ann. Add acme-demo too?"
    );
    assert_eq!(applied(&board.fake, "AddAssignees").len(), 0);
    assert_eq!(moves_of(&board.fake, "PVTI_acme7_17"), 0);
    engine.until(|frame| item(frame, "acme-demo-17")["worker"]["id"].is_string());
    assert_eq!(starts_of(&site, "gh-17"), 1, "the start went on");

    let id = "1793534400020-answer-c";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "answer", "question": card,
        "questionAskedAt": asked["state"]["questions"][card]["askedAt"],
        "answer": "Yes", "attachments": [],
        "at": "2026-11-01T12:07:00.000Z", "doneAt": null, "note": null}}));
    let moved = engine
        .until(|frame| history(frame, "acme-demo-17").contains(&"moved to In Progress".to_owned()));

    assert!(
        history(&moved, "acme-demo-17").contains(&"assigned acme-demo".to_owned()),
        "{:?}",
        history(&moved, "acme-demo-17")
    );
    let assigns = applied(&board.fake, "AddAssignees");
    assert_eq!(assigns.len(), 1, "{:?}", mutation_names(&board.fake));
    assert_eq!(
        assigns[0]["variables"]["assigneeIds"],
        json!(["U_acme-demo"]),
        "only the user is added; ann stays"
    );
    assert_eq!(moves_of(&board.fake, "PVTI_acme7_17"), 1);
}

#[test]
fn a_repository_with_no_board_moves_nothing() {
    let site = Site::new();
    let board = Board::new(&site);

    let (_engine, claimed) = claimed_17(&site, &board, false);

    let lines = history(&claimed, "acme-demo-17");
    assert!(
        lines.contains(&"assigned acme-demo".to_owned()),
        "{lines:?}"
    );
    assert!(
        lines.iter().all(|line| !line.contains("move to")),
        "{lines:?}"
    );
    assert_eq!(applied(&board.fake, "AddAssignees").len(), 1);
    assert_eq!(
        applied(&board.fake, "MoveStatus").len(),
        0,
        "{:?}",
        mutation_names(&board.fake)
    );
}

// Final review 5 (Ruling P5, Review Focus 2): a refused claim write is one "could not …" line,
// and the start goes on.

const REFUSED: &str = r#"{"message": "Resource not accessible by integration"}"#;

/// Whether `lines` holds exactly one line that starts with `lead`.
fn one_line_led_by(lines: &[String], lead: &str) -> bool {
    lines.iter().filter(|line| line.starts_with(lead)).count() == 1
}

#[test]
fn a_refused_assign_is_one_line_and_the_start_goes_on() {
    let site = Site::new();
    let board = Board::new(&site);
    board.fake.fail_on("AddAssignees", 422, REFUSED);

    let (mut engine, claimed) = claimed_17(&site, &board, false);

    let lines = history(&claimed, "acme-demo-17");
    assert!(
        one_line_led_by(&lines, "could not assign acme-demo: "),
        "{lines:?}"
    );
    engine.until(|frame| item(frame, "acme-demo-17")["worker"]["id"].is_string());
    assert_eq!(starts_of(&site, "gh-17"), 1, "the start went on");
    assert_eq!(applied(&board.fake, "AddAssignees").len(), 0);
}

#[test]
fn a_viewer_that_does_not_read_is_one_line_and_the_start_goes_on() {
    let site = Site::new();
    let board = Board::new(&site);
    board.fake.fail_on("ViewerId", 422, REFUSED);

    let (mut engine, claimed) = claimed_17(&site, &board, false);

    let lines = history(&claimed, "acme-demo-17");
    assert!(one_line_led_by(&lines, "could not assign "), "{lines:?}");
    engine.until(|frame| item(frame, "acme-demo-17")["worker"]["id"].is_string());
    assert_eq!(starts_of(&site, "gh-17"), 1, "the start went on");
    assert_eq!(
        applied(&board.fake, "AddAssignees").len(),
        0,
        "no assign without the viewer's id"
    );
}

#[test]
fn a_refused_card_move_is_one_line_and_the_start_goes_on() {
    let site = Site::new();
    let board = Board::new(&site);
    board.fake.fail_on("MoveStatus", 422, REFUSED);

    let (mut engine, _) = claimed_17(&site, &board, true);
    let refused = engine.until(|frame| {
        history(frame, "acme-demo-17")
            .iter()
            .any(|line| line.starts_with("could not move to In Progress: "))
    });

    let lines = history(&refused, "acme-demo-17");
    assert!(
        one_line_led_by(&lines, "could not move to In Progress: "),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"assigned acme-demo".to_owned()),
        "{lines:?}"
    );
    engine.until(|frame| item(frame, "acme-demo-17")["worker"]["id"].is_string());
    assert_eq!(starts_of(&site, "gh-17"), 1, "the start went on");
    assert_eq!(moves_of(&board.fake, "PVTI_acme7_17"), 0);
}

// Final review 2 (spec §5.6): "No checks ran." is asked only when a later read of the same head
// still shows zero checks, and the poll reads a zero-checks head once more by itself, so a
// repository with no CI still gets its MERGE? card.

/// The questions of `frame` whose id is led by `lead`: (id, evidence).
fn asked_led_by(frame: &Value, lead: &str) -> Vec<(String, String)> {
    frame["state"]["questions"]
        .as_object()
        .map(|questions| {
            questions
                .iter()
                .filter(|(id, _)| id.starts_with(lead))
                .map(|(id, question)| {
                    let evidence = question["evidence"].as_str().unwrap_or_default();
                    (id.clone(), evidence.to_owned())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// P1 Task 11 (spec step 12): two threads on PR #31 past the gate's Yes. gh-21 gets the review
/// round with a key per thread and answers both in its `FIXED:` end; the engine pushes, then the
/// fake records exactly one reply per thread, the reviewers whose threads got one are asked
/// again, and the probes after it post nothing more.
#[test]
fn the_fake_records_one_reply_per_thread() {
    let site = Site::new();
    site.publishable();
    let gh_21 = json!({"turns": [{"delayMs": 200,
        "text": "Answered both.\nReply T1:\nSorted first.\nReply T2:\nSkipped the empty page.\nFIXED: 5f06c59"}]});
    site.worker_as("gh-21", Some(&gh_21));
    let (mut engine, fake) = prs_settled(&site);
    let first = fake.add_thread("acme/demo", 31, "reviewer-a").unwrap();
    let second = fake.add_thread("acme/demo", 31, "reviewer-b").unwrap();
    let plan = engine.current();

    engine.yes(&plan, "1793534400005-answer-g");

    let ended = engine.until(|frame| {
        history(frame, "acme-demo-21").contains(&"fix round ended: PR #31".to_owned())
    });
    let lines = history(&ended, "acme-demo-21");
    // The fake Worker names its own commit on top of `origin/main` (issue #90).
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("pushed gh-21 at b6621c6")),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"replied on src/app.rs:20".to_owned()),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"replied on src/app.rs:30".to_owned()),
        "{lines:?}"
    );
    let replies = |fake: &FakeGithub| -> Vec<(String, String)> {
        applied(fake, "AddPullRequestReviewThreadReply")
            .iter()
            .map(|reply| {
                (
                    reply["variables"]["threadId"].as_str().unwrap().to_owned(),
                    reply["variables"]["body"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };
    let mut posted = replies(&fake);
    posted.sort();
    assert_eq!(
        posted,
        vec![
            (
                first.clone(),
                "Sorted first.\n\n<!-- jarvis: reply -->".to_owned()
            ),
            (
                second.clone(),
                "Skipped the empty page.\n\n<!-- jarvis: reply -->".to_owned()
            ),
        ],
        "each reply marked as the engine's"
    );
    // The resolve's Copilot ask asks bots only; the re-request asks the people answered.
    let users = |fake: &FakeGithub| -> Vec<String> {
        let mut users: Vec<String> = applied(fake, "RequestReviews")
            .iter()
            .flat_map(|asked| {
                asked["variables"]["userIds"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
            .map(|id| id.as_str().unwrap().to_owned())
            .collect();
        users.sort();
        users
    };
    until_fake(&fake, |fake| !users(fake).is_empty());
    assert_eq!(
        users(&fake),
        ["U_reviewer_a", "U_reviewer_b"].map(str::to_owned)
    );

    engine.two_probes_later();

    assert_eq!(replies(&fake).len(), 2, "each thread answered once");
}

/// D7: a card moved to Done is classified again; its rating stays, nothing is rated.
#[test]
fn a_status_change_reclassifies_the_item_and_rates_nothing() {
    let site = Site::new();
    let board = Board::new(&site);
    let (mut engine, settled) = settled(&site, &board);

    board.fake.set_status("acme/demo#17", "Done").unwrap();
    engine.until(|frame| item(frame, ASKING)["class"] == "done");
    // The plan lost #17: the gate is asked again at the `Settled` after the change.
    let after = engine.gate_again(&settled);

    assert_eq!(item(&after, ASKING)["class"], "done");
    assert_eq!(item(&after, ASKING)["tier"], item(&settled, ASKING)["tier"]);
    assert_eq!(site.calls().len(), RATINGS, "no claude call");
}

/// D7: a changed body rates the Item again: its unanswered rating Question goes, the answered
/// one stays, the new rating asks its own, and the fake's log gains one call.
#[test]
fn a_body_change_rates_the_item_again_keeping_its_answered_questions() {
    let site = asking_site();
    let board = Board::new(&site);
    let (mut engine, settled) = settled(&site, &board);
    answer(
        &mut engine,
        &settled,
        "1793534400010-answer-a",
        ASKING_FIRST,
        Some("Keep them"),
    );
    engine.until(|frame| {
        doc(frame, "1793534400010-answer-a").is_some_and(|doc| doc["doneAt"].is_string())
    });

    board
        .fake
        .edit_issue(
            "acme/demo#17",
            body_edit("Store each audit entry, and its user's name."),
        )
        .unwrap();
    let rated = engine.until(|frame| {
        question(frame, ASKING_SECOND).is_null() && questions_of(frame, ASKING).len() == 3
    });

    let calls = site.logged(RATINGS + 1);
    assert_eq!(calls.len(), RATINGS + 1, "one call more");
    assert_eq!(item_of(&calls[RATINGS]), ASKING);
    assert!(
        calls[RATINGS]["stdin"]
            .as_str()
            .unwrap()
            .contains("and its user's name")
    );
    assert_eq!(
        question(&rated, ASKING_FIRST),
        question(&settled, ASKING_FIRST),
        "the answered Question stays"
    );
    assert!(item(&rated, ASKING)["tier"].is_string());
}

/// Under the batch's `newItems: ask` the new Items wait for a later start card, which lists
/// them alone (the board comes back without #19, so acme/demo follows no PR), `todo` and
/// `resume` ones (Ruling R37); then the batch's
/// rule set to `start` settles the batch again: the Items start and the card goes, with no
/// other event.
#[test]
fn under_new_items_gate_the_new_item_asks_a_later_gate() {
    let site = Site::new();
    gh_17_waits_on_a_question(&site);
    let board = Board::new(&site);
    let mut engine = every_item_done(&site, &board);
    new_items(&mut engine, "1793534400011-settings-g", "gate");

    board.restore_without(&["PVTI_acme7_19"]);
    let asked = engine.until(|frame| later_gate(frame).is_some());

    let (first_later, listed) = later_gate(&asked).unwrap();
    // The batch's rule holds every repository's new Items (P3 Task 4a), the `resume` #20 too: a
    // waiting resume Item is a row that starts no Worker (Ruling R37).
    assert_eq!(listed, ["acme-demo-20", "acme-demo-17", "acme-api-5"]);
    let resumes: Vec<&Value> = asked["state"]["questions"][&first_later]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["resumes"] == true)
        .map(|row| &row["item"])
        .collect();
    assert_eq!(resumes, [&json!("acme-demo-20")]);
    assert_eq!(
        item(&asked, "acme-demo-17")["next"],
        "waits for the gate's Yes"
    );
    assert!(item(&asked, "acme-demo-17")["worker"].is_null());
    assert!(
        asked["state"]["questions"]["b1-1"].is_object(),
        "the answered first gate stays"
    );
    assert_eq!(starts_of(&site, "gh-17"), 0, "no Worker before the gate");
    // The first later gate rings (it replaced none); its `notify` follows the snapshot that
    // showed it, so read on to it.
    engine.notice(&first_later);
    // A rate limit stops the probes until its reset: what happens before it is the taken
    // doc's own doing (the actor settles the Run again), not a probe's dispatch.
    let reset = now_secs() + 20;
    board.fake.set_reset(FakeResource::Graphql, reset).unwrap();
    board.fake.set_remaining(FakeResource::Graphql, 0);
    let _limited = engine.until(|frame| frame["github"]["state"] == "limited");
    board.fake.set_remaining(FakeResource::Graphql, 4000);

    new_items(&mut engine, "1793534400012-settings-a", "auto");
    // The start's decision (its Worker written with no id yet) is the taken doc's doing; the
    // start itself reads the issue for its prompt (P1 Task 8), which waits for the reset, and
    // the gate goes once the start lands.
    let decided = engine.until(|frame| !item(frame, "acme-demo-17")["worker"].is_null());
    assert!(
        now_secs() < reset,
        "the start was decided before the limit's reset"
    );
    assert_eq!(batch(&decided)["state"], "open");
    let started_17 = engine.until(|frame| {
        item(frame, "acme-demo-17")["worker"]["id"].is_string()
            && frame["state"]["questions"][&first_later].is_null()
    });
    assert_eq!(
        later_gate(&started_17),
        None,
        "no row left: the gate is gone"
    );

    assert_eq!(starts_of(&site, "gh-17"), 1, "the waiting Item started");
}

#[test]
fn a_head_with_no_checks_is_read_again_and_asks_no_checks_ran() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled(&site);
    let plan = engine.current();
    engine.yes(&plan, "1793534400005-answer-g");
    let lead = "merge-acme-demo-21-313131313131";
    engine.until(|frame| frame["state"]["questions"][lead].is_object());

    // The head's checks are gone (a re-run that never reports): the rollup's change is one
    // read, and after it nothing moves the PR's line.
    fake.set_checks("acme/demo", 31, Value::Null).unwrap();
    let first = engine.until(|frame| item(frame, "acme-demo-21")["pr"]["gates"][1] == "na");
    assert!(
        asked_led_by(&first, lead)
            .iter()
            .all(|(_, evidence)| !evidence.contains("No checks ran.")),
        "the first read with zero checks asks nothing"
    );
    let asked = engine.until(|frame| {
        asked_led_by(frame, lead)
            .iter()
            .any(|(_, evidence)| evidence.contains("No checks ran."))
    });

    let cards = asked_led_by(&asked, lead);
    assert_eq!(
        cards,
        vec![(
            format!("{lead}-1"),
            "No conflict on 313131313131. Method: squash. No checks ran. Nothing tested this change."
                .to_owned()
        )],
        "the open card is asked again in its place"
    );
}

/// Issue #152: PR #31's head runs `pr.yml` on a push to a PR and on a reopen, and its checks
/// never came: the second read with zero checks starts CI once by itself, closing and reopening
/// the PR on the fake, with its line, and the PR card waits on "CI did not start".
#[test]
fn ci_that_did_not_start_is_started_once_by_a_close_and_reopen() {
    let site = Site::new();
    let dir = site.path("github-prs");
    copy_dir(&testkit::github::prs_fixtures_dir(), &dir);
    let pulls = dir.join("pulls-acme-demo.graphql.json");
    let mut served: Value = serde_json::from_str(&fs::read_to_string(&pulls).unwrap()).unwrap();
    let workflows = json!({"object": {"entries": [
        {"name": "pr.yml", "object": {"text": "on: pull_request\n"}},
    ]}});
    for response in served["responses"].as_array_mut().unwrap() {
        for node in response["body"]["data"]["repository"]
            .as_object_mut()
            .into_iter()
            .flat_map(|repository| repository.values_mut())
            .filter(|node| node["number"] == 31)
        {
            if let Some(commit) = node.pointer_mut("/commits/nodes/0/commit") {
                commit["workflows"] = workflows.clone();
            }
        }
    }
    fs::write(&pulls, served.to_string()).unwrap();
    let (mut engine, fake) = prs_settled_on(&site, &dir);
    let plan = engine.current();
    engine.yes(&plan, "1793534400005-answer-g");
    engine
        .until(|frame| frame["state"]["questions"]["merge-acme-demo-21-313131313131"].is_object());

    fake.set_checks("acme/demo", 31, Value::Null).unwrap();
    let line = "closed and reopened PR #31 to start CI on 313131313131";
    let started = engine.until(|frame| {
        frame["state"]["items"]["acme-demo-21"]["history"]
            .as_object()
            .is_some_and(|history| history.values().any(|written| written == line))
    });

    let names: Vec<String> = mutation_names(&fake)
        .into_iter()
        .filter(|name| name.ends_with("PullRequest"))
        .collect();
    assert_eq!(names, ["ClosePullRequest", "ReopenPullRequest"]);
    assert_eq!(
        item(&started, "acme-demo-21")["pr"]["wait"]["text"],
        "CI did not start"
    );
}

/// Ruling B-F1: a body edited while the Item's own rating runs (spec §3, Polling: "when the
/// text changed, it is rated again"): once that rating ends the Item is rated again on the
/// new text, both ratings are counted, and the first rating's unanswered Questions go.
#[test]
fn a_body_change_during_the_items_own_rating_rates_it_again() {
    let site = asking_site();
    let mut slow = question_fixture();
    // Long enough for the baseline, the edit and the probe that sees it (a probe every quarter
    // second), on a slow runner too.
    slow["delayMs"] = json!(3000);
    site.rate_as(ASKING, Some(&slow));
    let board = Board::new(&site);
    let mut engine = in_process::serve(&site, &board.fake);
    engine.start(START_ID);
    let deadline = Instant::now() + common::WAIT;
    while !site.calls().iter().any(|call| item_of(call) == ASKING) {
        assert!(Instant::now() < deadline, "#17's rating did not start");
        thread::sleep(Duration::from_millis(20));
    }
    site.rate_as(ASKING, Some(&question_fixture()));
    // The start and the Board commit write `lastWake` too: one probe after that snapshot is
    // past the baseline, whichever wrote it, so the edit is a change the poll sees.
    let woke = engine.current();
    engine.probed_after(&woke);

    board
        .fake
        .edit_issue(
            "acme/demo#17",
            body_edit("Store each audit entry, and its user's name."),
        )
        .unwrap();
    // The second rating's result: its Questions are numbered after the first's. Under load the
    // first rating can end before the probe sees the edit, and the batch then settles once
    // before the second rating (its text hash differs, so it is rated again all the same).
    let settled = engine.until(|frame| {
        batch(frame)["state"] == "open"
            && gate(frame).is_some()
            && common::started(frame, START_ID)
            && questions_of(frame, ASKING).contains(&format!("{ASKING}-3"))
    });

    let calls: Vec<Value> = site
        .calls()
        .into_iter()
        .filter(|call| item_of(call) == ASKING)
        .collect();
    assert_eq!(calls.len(), 2, "#17 is rated again");
    assert!(
        calls[1]["stdin"]
            .as_str()
            .unwrap()
            .contains("and its user's name")
    );
    assert_eq!(
        questions_of(&settled, ASKING).len(),
        2,
        "the second rating's Questions only"
    );
}

/// Ruling B-F1, the race the Task 6 review traced: the probe that sees #17's edit reads the
/// text of #20 (rated, edited too) slowly, and #17's own rating ends meanwhile. Its change
/// lands after that rating, so it must carry #17's new text hash: else the rating of the old
/// text is kept, and nothing rates #17 again until a later edit.
#[test]
fn a_rating_that_ends_while_the_probe_reads_another_text_is_rated_again() {
    const OTHER: &str = "acme-demo-20";
    let site = asking_site();
    let mut slow = question_fixture();
    slow["delayMs"] = json!(3000);
    site.rate_as(ASKING, Some(&slow));
    let board = Board::new(&site);
    let mut engine = in_process::serve(&site, &board.fake);
    engine.start(START_ID);
    // #20 rated (the poll holds its rating), #17's rating running.
    engine.until(|frame| {
        item(frame, OTHER)["tier"].is_string()
            && site.calls().iter().any(|call| item_of(call) == ASKING)
    });
    site.rate_as(ASKING, Some(&question_fixture()));
    let woke = engine.current();
    engine.probed_after(&woke);

    // Longer than what is left of #17's rating: it ends while the probe waits on #20's text.
    board
        .fake
        .delay_next_on("ReadRatingFacts", 20, Duration::from_secs(6));
    for (number, body) in [
        (17, "Store each audit entry, and its user's name."),
        (20, "A new body for #20."),
    ] {
        board
            .fake
            .edit_issue(&format!("acme/demo#{number}"), body_edit(body))
            .unwrap();
    }
    let ratings_of = |id: &str| -> Vec<Value> {
        site.calls()
            .into_iter()
            .filter(|call| item_of(call) == id)
            .collect()
    };
    // The probe's slow read of #20's text is answered (the fake records a request as it
    // answers it); #17's rating ended before that. Then its change lands, and #17 is rated
    // again on the new text, or never.
    until_fake(&board.fake, |fake| {
        fake.requests()
            .iter()
            .filter(|request| {
                operation(request).as_deref() == Some("ReadRatingFacts")
                    && request.body.as_ref().is_some_and(|body| {
                        body["variables"]["name"] == "demo" && body["variables"]["number"] == 20
                    })
            })
            .count()
            >= 2
    });
    let first = &ratings_of(ASKING)[0]["pid"];
    assert!(
        site.log()
            .iter()
            .any(|line| line["end"].is_number() && line["pid"] == *first),
        "#17's first rating ended before the change landed"
    );
    let deadline = Instant::now() + WAIT;
    while ratings_of(ASKING).len() < 2 {
        assert!(
            Instant::now() < deadline,
            "#17 is not rated again: it keeps the rating of its old text"
        );
        thread::sleep(Duration::from_millis(20));
    }

    let calls = ratings_of(ASKING);
    assert!(
        calls[1]["stdin"]
            .as_str()
            .unwrap()
            .contains("and its user's name")
    );
}

/// 3B-U4, Ruling 3B-P13, Review Focus 5: a probe that fails for good shows the board's error on
/// the batch, which goes on waiting at its gate, and the next probe that reads clears it.
/// (User-flow P3 dropped the stored wakes: the probes are counted on the fake.)
#[test]
fn a_probe_that_fails_for_good_shows_the_error_until_the_next_probe_reads() {
    let site = Site::new();
    let board = Board::new(&site);
    let (mut engine, at_gate) = settled(&site, &board);
    engine.probed_after(&at_gate);
    let probes = board.sent("ProbeProject");
    let refused = r#"{"message": "Validation Failed"}"#;
    board.fake.next_status_on("ProbeProject", 422, refused);
    board.fake.next_status_on("ProbeProject", 422, refused);

    let unread = engine.until(|frame| batch(frame)["boardError"].is_string());
    let cleared = engine.until(|frame| batch(frame)["boardError"].is_null());

    assert!(
        batch(&unread)["boardError"]
            .as_str()
            .unwrap()
            .contains("Validation Failed"),
        "{}",
        batch(&unread)["boardError"]
    );
    assert_eq!(batch(&unread)["state"], "open", "the batch goes on");
    assert_eq!(unread["state"]["items"], at_gate["state"]["items"]);
    assert_eq!(unread["state"]["questions"], at_gate["state"]["questions"]);
    assert_eq!(batch(&cleared)["state"], "open");
    assert!(
        board.sent("ProbeProject") >= probes + 3,
        "the probe that read, after the two refused, cleared it"
    );
    assert_eq!(doc(&cleared, START_ID).unwrap()["note"], Value::Null);
}

/// Review of 3B Task 8: a reaction's read that fails for good is no board error: the probe
/// itself read, and goes in as a probe. (User-flow P3: watched up to the second probe after
/// the failed read, counted on the fake.)
#[test]
fn a_reaction_that_fails_for_good_shows_no_board_error() {
    let site = Site::new();
    let board = Board::new(&site);
    let (mut engine, _) = settled(&site, &board);
    board
        .fake
        .next_status_on("ReadIssues", 422, r#"{"message": "Validation Failed"}"#);
    let issues = board.sent("ReadIssues");

    board
        .fake
        .edit_issue("acme/demo#17", IssueEdit::default())
        .unwrap();
    board.sent_more("ReadIssues", issues);
    let probes = board.sent("ProbeProject");
    // Every state from the failed read on, up to two probes after it.
    let mut shown = false;
    let deadline = Instant::now() + WAIT;
    while board.sent("ProbeProject") < probes + 2 {
        assert!(Instant::now() < deadline, "two probes not in time");
        shown |= batch(&engine.current())["boardError"].is_string();
        thread::sleep(Duration::from_millis(20));
    }
    shown |= batch(&engine.current())["boardError"].is_string();

    assert!(!shown, "no board error shown");
}

/// Review Focus 5: a rate limit while the batch waits at its gate shows once, sends no probe
/// before its reset, keeps the batch waiting, and the probes go on after the reset. (User-flow P3
/// dropped the stored wakes: the first probe after the limit is seen on the fake.)
#[test]
fn a_rate_limit_while_waiting_shows_once_sends_no_probe_until_the_reset_and_keeps_the_gate() {
    let site = Site::new();
    let board = Board::new(&site);
    let (mut engine, settled) = settled(&site, &board);
    let reset = now_secs()
        // Past the next probe on a slow runner too: the client keeps the reset it was told
        // (moving the fake's later would not reach it), so the margin is the robustness.
        + 4;
    board.fake.set_reset(FakeResource::Graphql, reset).unwrap();
    board.fake.set_remaining(FakeResource::Graphql, 0);

    let limited = engine.until(|frame| frame["github"]["state"] == "limited");
    let probes = board.sent("ProbeProject");
    // The client holds every call back until the reset: the budget left may come back now.
    board.fake.set_remaining(FakeResource::Graphql, 4000);
    let reset_ms = u128::from(reset) * 1000;
    // Up to the first probe after the limit, noting whether the notice came again and whether
    // the batch left its gate.
    let mut again = 0_u32;
    let mut was_limited = true;
    let mut left_waiting = false;
    let deadline = Instant::now() + WAIT;
    while board.sent("ProbeProject") == probes {
        assert!(
            Instant::now() < deadline,
            "no probe after the limit in time"
        );
        let frame = engine.current();
        let is_limited = frame["github"]["state"] == "limited";
        if is_limited && !was_limited {
            again += 1;
        }
        was_limited = is_limited;
        left_waiting |= batch(&frame)["state"] != "open";
        thread::sleep(Duration::from_millis(20));
    }
    let seen_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    // The limit's own timer may lift it at the reset before this probe, and the loop's
    // `current` may have read that one `ok` snapshot: read the state as of now, not a next one.
    let after = engine.current_once(|frame| frame["github"]["state"] == "ok");

    assert_eq!(batch(&limited)["state"], "open");
    assert!(!left_waiting, "the batch kept waiting");
    assert!(
        seen_ms >= reset_ms,
        "the first probe after the limit is past its reset: seen at {seen_ms}, reset {reset_ms}"
    );
    assert_eq!(again, 0, "the notice showed once");
    assert_eq!(after["github"]["state"], "ok");
    assert_eq!(gate(&after), gate(&settled));
}

/// Ruling B-T10e: the reaction reads as a probe, so at the reserve it waits for the reset,
/// unsent, while a user's read still goes out. Each rating's facts cost 730 points here (the
/// client expects an operation to cost what it last did): the start's five ratings leave
/// about 1340 of 5000, above the reserve (1000) for the probes, below it plus one more read
/// of facts. (User-flow P3: the hold is read two probes after the edit, not on a wake.)
#[test]
fn the_reaction_is_held_back_at_the_reserve_while_a_user_read_goes_out() {
    let site = Site::new();
    let board = Board::new(&site);
    board.change_facts(|served| {
        for response in served["responses"].as_array_mut().unwrap() {
            response["body"]["data"]["rateLimit"] = json!({"cost": 730});
        }
    });
    // A reset five minutes on: near the reserve the interval spreads what is left to the
    // reset, so a nearer one keeps the probes coming in seconds.
    let reset = now_secs() + 300;
    board.fake.set_reset(FakeResource::Graphql, reset).unwrap();
    let (mut engine, settled) = settled(&site, &board);
    let facts = board.facts_sent(17);

    board
        .fake
        .edit_issue(
            "acme/demo#17",
            body_edit("Store each audit entry, and its user's name."),
        )
        .unwrap();
    // The probe that sees the edit, and one after: the reaction's read waits for the reset.
    let held = engine.after_probes(2);
    answer(
        &mut engine,
        &held,
        "1793534400010-answer-c",
        "acme-demo-13-1",
        Some("Yes"),
    );
    let calls = site.logged(RATINGS + 1);

    assert_eq!(
        item_of(&calls[RATINGS]),
        "acme-demo-13",
        "the user's rating went out"
    );
    assert_eq!(
        board.facts_sent(17),
        facts,
        "the reaction's read was not sent"
    );
    assert_eq!(
        item(&engine.current(), ASKING)["tier"],
        item(&settled, ASKING)["tier"]
    );
}

/// The Task 5 review: the gate's Yes is the user's action, and the reserve is kept for the
/// user's actions. At the reserve (the probes wait for the reset) its `Work::ReadPr`s read
/// each followed PR at once, so the batch settles without waiting for the reset. (User-flow P3:
/// the hold is read one probe after the reserve, not on a wake. CI speed Task 6: the budget
/// is at the reserve from the start, as a wait for "the probe that saw the reserve" never
/// ended when another GraphQL answer saw it first: the client then sends no probe.)
#[test]
fn a_gates_yes_at_the_reserve_reads_its_prs_at_once() {
    let site = Site::new();
    let (mut engine, fake) = prs_settled_at_the_reserve(&site);
    let held = engine.current();

    engine.yes(&held, "1793534400005-answer-g");

    until_fake(&fake, |fake| {
        FOLLOWED.iter().all(|number| facts_reads(fake, *number) > 1)
    });
    assert_eq!(pulls_probes(&fake), 0, "no probe went out");
}

// Review desk Task 4: a review item lives by its PR, not by the search. The Reviews batch is
// made in the store (`common::make_b1_the_reviews_batch`), so it resumes with no start card
// answered. The fake's viewer is the stub `gh`'s login, so acme/api#482 asks the user.

/// The review item of acme/api#482.
const REVIEW: &str = "acme-api-482";

/// The engine served again on a store whose batch `b1` is the Reviews batch, once the review
/// item of acme/api#482 is in it, and the fake's request count then. The probes keep the
/// fake's own pace (no early reset): seconds apart, so a test can act between two reads.
fn reviews_served(site: &Site) -> (Engine, FakeGithub, usize) {
    let fake = common::fake();
    common::serve_reviews(site, &fake);
    let mut engine = in_process::serve(site, &fake);
    engine.start(START_ID);
    engine.settled(START_ID);
    drop(engine);
    common::make_b1_the_reviews_batch(site);
    let from = fake.requests().len();
    let mut engine = in_process::serve(site, &fake);
    engine.until(|frame| item(frame, REVIEW)["class"] == "in-review");
    (engine, fake, from)
}

/// The review searches the fake answered since its request `from`.
fn searches_since(fake: &FakeGithub, from: usize) -> usize {
    fake.requests()
        .iter()
        .skip(from)
        .filter(|request| {
            request
                .body
                .as_ref()
                .is_some_and(|body| body["operationName"] == "ReviewRequests")
        })
        .count()
}

/// Waits until the fake answered `searches` more review searches than at its request `from`,
/// and a moment for the last one's answer to land.
fn until_searches(fake: &FakeGithub, from: usize, searches: usize) {
    let deadline = Instant::now() + WAIT;
    while searches_since(fake, from) < searches {
        assert!(
            Instant::now() < deadline,
            "timed out at {searches} searches"
        );
        thread::sleep(Duration::from_millis(20));
    }
    thread::sleep(Duration::from_millis(300));
}

/// Whether any request since `from` is `operation` about #482.
fn asked_for_482(fake: &FakeGithub, from: usize, operation: &str) -> bool {
    fake.requests()
        .iter()
        .skip(from)
        .any(|request| common::asks_for(request, operation, 482))
}

/// The review item's engine-only review as the store holds it.
fn stored_review(site: &Site) -> Value {
    stored(site)["hud"]["items"][REVIEW]["requestedReview"].clone()
}

/// The search no longer asks the viewer for #482.
fn request_dropped(node: &mut Value) {
    node["reviewRequests"]["nodes"]
        .as_array_mut()
        .unwrap()
        .retain(|request| request["requestedReviewer"]["login"] != common::ME);
}

/// Review Focus 2: a review item's number is a PR's. The poll, its reactions and its PR reads
/// read no issue of acme/api#482.
#[test]
fn the_poll_reads_no_review_item_as_an_issue() {
    let site = Site::new();
    let (engine, fake, from) = reviews_served(&site);
    let now = fake.requests().len();
    // A push moves the search's line: the poll reacts to a change of the review item.
    common::change_review(&site, &fake, 482, |node| {
        node["headRefOid"] = json!("4828282828282828282828282828282828282828");
    });
    until_searches(&fake, now, 3);

    assert!(!asked_for_482(&fake, from, "ReadIssues"), "no issue read");
    assert!(asked_for_482(&fake, from, "PrFacts"), "read as a PR");
    drop(engine);
}

/// No token before Start (F10): a review item is never rated, so no rating facts of it are read.
#[test]
fn no_rating_facts_read_for_a_review_item() {
    let site = Site::new();
    let (mut engine, fake, from) = reviews_served(&site);
    until_searches(&fake, from, 3);

    assert!(!asked_for_482(&fake, from, "ReadRatingFacts"));
    assert!(
        item(&engine.current(), REVIEW)["tier"].is_null(),
        "not rated"
    );
}

/// A search can miss a PR once (its index lags): the item stays as it was, not unlisted and
/// its PR not read for it, and the PR listed again is the same request.
#[test]
fn one_missing_read_withdraws_nothing() {
    let site = Site::new();
    let (mut engine, fake, _) = reviews_served(&site);
    let from = fake.requests().len();
    until_searches(&fake, from, 1);

    let before = fake.requests().len();
    common::change_review(&site, &fake, 482, request_dropped);
    until_searches(&fake, before, 1);
    let recorded = testkit::github::reviews_fixtures_dir().join("pulls-acme-api.graphql.json");
    fs::copy(&recorded, site.path("pulls-acme-api.graphql.json")).unwrap();
    fake.serve_file(&site.path("pulls-acme-api.graphql.json"))
        .unwrap();
    let back = fake.requests().len();
    until_searches(&fake, back, 2);

    let now = engine.current();
    assert_eq!(item(&now, REVIEW)["class"], "in-review");
    assert!(
        !history(&now, REVIEW).contains(&"review request withdrawn".to_owned()),
        "{:?}",
        history(&now, REVIEW)
    );
    let review = stored_review(&site);
    assert!(review.get("unlisted").is_none(), "{review}");
    assert!(review.get("request").is_none(), "{review}");
}

/// A read that fails is no miss: after one complete read that did not list the PR, failed
/// searches withdraw nothing and unlist nothing.
#[test]
fn an_incomplete_read_withdraws_nothing() {
    let site = Site::new();
    let (mut engine, fake, _) = reviews_served(&site);
    let from = fake.requests().len();
    until_searches(&fake, from, 1);

    let before = fake.requests().len();
    common::change_review(&site, &fake, 482, request_dropped);
    until_searches(&fake, before, 1);
    fake.fail_on("ReviewRequests", 422, r#"{"message": "Validation Failed"}"#);
    let failing = fake.requests().len();
    until_searches(&fake, failing, 2);

    let now = engine.current();
    assert_eq!(item(&now, REVIEW)["class"], "in-review");
    assert!(
        !history(&now, REVIEW).contains(&"review request withdrawn".to_owned()),
        "{:?}",
        history(&now, REVIEW)
    );
    assert!(stored_review(&site).get("unlisted").is_none());
}

/// The other side of the two above: two complete reads in a row that do not list the PR read
/// it once, and with no review of the user on it the request was withdrawn.
#[test]
fn a_request_gone_for_two_reads_is_withdrawn() {
    let site = Site::new();
    let (mut engine, fake, _) = reviews_served(&site);

    common::change_review(&site, &fake, 482, request_dropped);
    let ended = engine.until(|frame| item(frame, REVIEW)["class"] == "skipped");

    assert_eq!(item(&ended, REVIEW)["next"], "review request withdrawn");
    assert_eq!(fake.mutations(), Vec::<Value>::new(), "no write");
}

/// The user reviewed on GitHub: the review drops the request and the PR leaves the search. The
/// PR read takes that review as the verdict, its approved head too, and the item stays.
#[test]
fn a_review_sent_on_github_keeps_the_item_as_its_verdict() {
    let site = Site::new();
    let (mut engine, fake, _) = reviews_served(&site);

    fake.add_review("acme/api", 482, common::ME, "APPROVED")
        .unwrap();
    let taken =
        engine.until(|frame| item(frame, REVIEW)["requestedReview"]["verdict"]["onGithub"] == true);

    let review = &item(&taken, REVIEW)["requestedReview"];
    assert_eq!(review["verdict"]["event"], "approve");
    assert_eq!(review["approvedHead"], review["head"]);
    assert_eq!(item(&taken, REVIEW)["class"], "in-review");
    assert!(history(&taken, REVIEW).contains(&"reviewed on GitHub".to_owned()));
}

/// Fix round 1: the request was taken back while the engine was down. The resumed read does
/// not list the PR and counts as one miss; one more complete read without it withdraws it.
#[test]
fn a_request_withdrawn_while_down_is_withdrawn_after_one_more_read() {
    let site = Site::new();
    let (engine, fake, _) = reviews_served(&site);
    drop(engine);
    common::change_review(&site, &fake, 482, request_dropped);

    let mut engine = in_process::serve(&site, &fake);
    let ended = engine.until(|frame| item(frame, REVIEW)["class"] == "skipped");

    assert_eq!(item(&ended, REVIEW)["next"], "review request withdrawn");
}

/// The maintainer's point 5, end to end: a PR back to draft has no row, but the search still
/// lists it, so two complete reads unlist nothing and its request round stays.
#[test]
fn a_pr_back_to_draft_is_never_unlisted() {
    let site = Site::new();
    let (mut engine, fake, _) = reviews_served(&site);

    common::change_review(&site, &fake, 482, |node| node["isDraft"] = json!(true));
    let from = fake.requests().len();
    until_searches(&fake, from, 3);

    let review = stored_review(&site);
    assert!(review.get("unlisted").is_none(), "{review}");
    assert!(review.get("request").is_none(), "{review}");
    assert_eq!(item(&engine.current(), REVIEW)["class"], "in-review");
}

// Review desk Task 10: the review write end to end. The Review card comes with Task 11, so the
// user's confirmed send is put in the store, as an answer would leave it, and the engine served
// again: its resumed read of #482 sends the review once at the head it read.

/// The head of acme/api#482 as the review fixtures serve it.
const REVIEW_HEAD: &str = "4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a";

/// The review item's send of an approval at [`REVIEW_HEAD`], confirmed by an engine whose
/// write guard is `guarded`, put in the store.
fn confirm_an_approval(site: &Site, guarded: bool) {
    put_send(site, &json!({ "phase": "confirmed", "guarded": guarded }));
}

/// The review item's send of an approval at [`REVIEW_HEAD`] with the fields of `phase` (its
/// `phase` and the rest), put in the store.
fn put_send(site: &Site, phase: &Value) {
    let path = site.path("data/store.json");
    let mut store = stored(site);
    let mut send = json!({ "head": REVIEW_HEAD, "event": "approve", "body": "Looks right." });
    send.as_object_mut()
        .unwrap()
        .extend(phase.as_object().unwrap().clone());
    store["hud"]["items"][REVIEW]["requestedReview"]["pendingSend"] = send;
    fs::write(&path, store.to_string()).unwrap();
}

/// Waits until the store holds no pending send of the review item.
fn until_no_pending_send(site: &Site) {
    let deadline = Instant::now() + WAIT;
    while stored_review(site).get("pendingSend").is_some() {
        assert!(Instant::now() < deadline, "timed out with a pending send");
        thread::sleep(Duration::from_millis(20));
    }
}

/// The `AddPullRequestReview` requests the fake received.
fn review_sends(fake: &FakeGithub) -> usize {
    fake.requests()
        .iter()
        .filter(|request| {
            request
                .body
                .as_ref()
                .is_some_and(|body| body["operationName"] == "AddPullRequestReview")
        })
        .count()
}

/// A confirmed approval goes out once at the head the read found, and GitHub's answer is the
/// item's verdict: sent by Jarvis, its approval of the head held.
#[test]
fn a_submitted_review_records_its_verdict() {
    let site = Site::new();
    let (engine, fake, _) = reviews_served(&site);
    drop(engine);
    confirm_an_approval(&site, false);

    let mut engine = in_process::serve(&site, &fake);
    let sent = engine.until(|frame| !item(frame, REVIEW)["requestedReview"]["verdict"].is_null());

    let review = &item(&sent, REVIEW)["requestedReview"];
    assert_eq!(review["verdict"]["event"], "approve");
    assert_eq!(review["verdict"]["commit"], REVIEW_HEAD);
    assert!(review["verdict"].get("onGithub").is_none(), "{review}");
    assert_eq!(review["approvedHead"], REVIEW_HEAD);
    assert!(history(&sent, REVIEW).contains(&"approved PR #482 at 4a4a4a4a4a4a".to_owned()));
    let applied = fake.mutations();
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0]["variables"]["commitOID"], REVIEW_HEAD);
    until_no_pending_send(&site);
}

/// Under the write guard a confirmed review is a "would" line, once per head and event, and
/// no verdict: a second confirm of the same head writes no second line.
#[test]
fn a_guarded_review_is_a_would_line_once_per_head() {
    let site = Site::new();
    let (engine, fake, _) = reviews_served(&site);
    drop(engine);
    let would = "would approve PR #482 at 4a4a4a4a4a4a".to_owned();

    for _ in 0..2 {
        confirm_an_approval(&site, true);
        let engine = in_process::serve_with(&site, &fake, true);
        until_no_pending_send(&site);
        drop(engine);
    }

    let lines: Vec<String> = stored(&site)["hud"]["items"][REVIEW]["history"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(|line| line.as_str().map(str::to_owned))
        .collect();
    assert_eq!(
        lines.iter().filter(|line| **line == would).count(),
        1,
        "{lines:?}"
    );
    assert!(stored_review(&site).get("verdict").is_none());
    assert_eq!(review_sends(&fake), 0);
    assert_eq!(fake.mutations(), Vec::<Value>::new());
}

/// The engine stopped after a send's answer was lost: the next run's read decides it, and sends
/// nothing. GitHub shows no review, so the user's text stays in `unsent`. (A send cut off in
/// `Sending` waits a minute after the restart for its read: the domain tests hold that.)
#[test]
fn a_lost_send_is_decided_by_the_next_runs_read() {
    let site = Site::new();
    let (engine, fake, _) = reviews_served(&site);
    drop(engine);
    // Its request left long before this run: the read is settled enough to say "not sent".
    put_send(
        &site,
        &json!({ "phase": "lost", "leftAt": "2026-01-01T00:00:00.000Z",
            "lostAt": "2026-01-01T00:00:01.000Z" }),
    );

    let engine = in_process::serve(&site, &fake);
    until_no_pending_send(&site);
    drop(engine);

    let review = stored_review(&site);
    assert_eq!(review["unsent"]["body"], "Looks right.", "{review}");
    assert!(review.get("verdict").is_none());
    assert_eq!(review_sends(&fake), 0);
}

/// A guarded engine stored a confirmed send; the next engine runs without the guard: the
/// confirm was only a "would", so nothing is sent and the text stays.
#[test]
fn a_send_confirmed_under_the_guard_is_not_sent_by_an_unguarded_engine() {
    let site = Site::new();
    let (engine, fake, _) = reviews_served(&site);
    drop(engine);
    confirm_an_approval(&site, true);

    let engine = in_process::serve(&site, &fake);
    until_no_pending_send(&site);
    drop(engine);

    let review = stored_review(&site);
    assert_eq!(review["unsent"]["body"], "Looks right.", "{review}");
    assert!(review.get("verdict").is_none());
    assert_eq!(review_sends(&fake), 0);
    assert_eq!(fake.mutations(), Vec::<Value>::new());
}

// Review desk Task 15: APPROVE n end to end. The PRs acme/api#482 and #480 are put in the
// store as Start left them in the lane (read at their heads, the change facts docs
// only); the fake's reads find their checks green.

/// The review item of acme/api#480.
const OTHER: &str = "acme-api-480";
/// The head of acme/api#480 as the review fixtures serve it.
const OTHER_HEAD: &str = "4848484848484848484848484848484848484848";

/// Review item `item`'s review put in the store as a lane row Start opened at `head`.
fn opened_in_the_lane(site: &Site, item: &str, head: &str) {
    let path = site.path("data/store.json");
    let mut store = stored(site);
    let review = &mut store["hud"]["items"][item]["requestedReview"];
    review["headInFork"] = json!(false);
    review["started"] = json!({"head": head, "request": 0, "card": "b1-1",
        "at": "2026-12-07T09:00:00.000Z", "automatic": false});
    review["changes"] = json!({"head": head, "kind": "docs", "additions": 12, "deletions": 0, "files": 1,
        "filesComplete": true, "botCommitsOnly": false});
    review["read"] = json!({"head": head, "summary": "It fixes a typo in the README.",
        "risk": "low", "proposed": "approve", "byRule": false,
        "at": "2026-12-07T09:30:00.000Z"});
    // The checks an earlier read found; the Confirm's read finds them again.
    review["checks"] = json!({"head": head,
        "counts": {"pass": 1, "fail": 0, "pending": 0, "skipping": 0, "cancel": 0}});
    fs::write(&path, store.to_string()).unwrap();
}

/// Whether `frame` shows review item `item` in the fast lane.
fn in_the_lane(frame: &Value, item: &str) -> bool {
    frame["itemViews"][item]["review"]["lane"]["inLane"] == true
}

/// APPROVE n asks one card over both rows; its Confirm reads each PR and sends one approval
/// per row, with no text, at the head that read found.
#[test]
fn confirm_sends_one_approval_per_row_at_its_read_commit() {
    let site = Site::new();
    let (mut engine, fake, _) = reviews_served(&site);
    engine.until(|frame| item(frame, OTHER)["class"] == "in-review");
    drop(engine);
    opened_in_the_lane(&site, REVIEW, REVIEW_HEAD);
    opened_in_the_lane(&site, OTHER, OTHER_HEAD);

    let mut engine = in_process::serve(&site, &fake);
    engine.until(|frame| in_the_lane(frame, REVIEW) && in_the_lane(frame, OTHER));
    engine.send(
        &json!({"type": "inbox.add", "req": "approve-n", "id": "1796630000000-batchSettings-a",
        "doc": {"kind": "batchSettings", "batch": "b1", "newItems": null, "close": false,
            "approveLane": true, "at": "2026-12-07T10:00:00.000Z", "doneAt": null,
            "note": null}}),
    );
    let asked = engine.until(|frame| frame["state"]["questions"]["b1-approve-1"].is_object());
    let card = &asked["state"]["questions"]["b1-approve-1"];
    assert_eq!(card["options"], json!(["Back", "Confirm 2"]));
    engine.send(
        &json!({"type": "inbox.add", "req": "confirm", "id": "1796630000001-answer-c",
        "doc": {"kind": "answer", "question": "b1-approve-1",
            "questionAskedAt": card["askedAt"], "answer": "Confirm 2", "attachments": [],
            "at": "2026-12-07T10:01:00.000Z", "doneAt": null, "note": null}}),
    );
    let sent = engine
        .until(|frame| frame["state"]["questions"]["b1-approve-1"]["lane"]["result"].is_string());

    assert_eq!(
        sent["state"]["questions"]["b1-approve-1"]["lane"]["result"],
        "2 approved"
    );
    let mut commits: Vec<(Value, Value)> = fake
        .mutations()
        .iter()
        .map(|applied| {
            (
                applied["variables"]["commitOID"].clone(),
                applied["variables"]["event"].clone(),
            )
        })
        .collect();
    commits.sort_by_key(|(commit, _)| commit.to_string());
    assert_eq!(
        commits,
        [
            (json!(OTHER_HEAD), json!("APPROVE")),
            (json!(REVIEW_HEAD), json!("APPROVE"))
        ]
    );
    assert!(
        fake.mutations()
            .iter()
            .all(|applied| applied["variables"]["body"]
                .as_str()
                .unwrap_or("")
                .is_empty()),
        "no text"
    );
    assert_eq!(review_sends(&fake), 2);
}
