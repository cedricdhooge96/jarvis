//! The board reads against the fake GitHub: each scope type, the issue read by alias, the
//! project's board ids and the On Hold move. User text reaches GitHub byte for byte, in
//! GraphQL `variables` or a REST query parameter, never in a query's text.

#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

#[path = "common/github_client.rs"]
mod github_client;

use github_client::{client, fake_serving, guarded};
use jarvis_engine::domain::{CallKind, GithubState, IssueKey, ProbeKey, RepoName, Source};
use jarvis_engine::github::{
    MoveOutcome, ReadError, ScopeItem, ScopeRead, issue_cards, move_status, probe_scope,
    read_issues, read_issues_of, read_rating_facts, read_scope, read_scope_as,
};
use serde_json::Value;
use testkit::github::{FakeGithub, RecordedRequest, Resource as FakeResource, fixture};

const ITEMS: &str = "project-acme-7-items.graphql.json";
const ISSUES_PATH: &str = "/repos/acme/api/issues";

fn project(query: Option<&str>, view: Option<u32>) -> Source {
    Source::Iteration {
        project: "acme/7".to_owned(),
        query: query.map(str::to_owned),
        view,
    }
}

fn repo(label: Option<&str>, milestone: Option<&str>, search: Option<&str>) -> Source {
    Source::Label {
        repo: "acme/api".to_owned(),
        label: label.map(str::to_owned),
        milestone: milestone.map(str::to_owned),
        search: search.map(str::to_owned),
    }
}

fn repo_name(text: &str) -> RepoName {
    RepoName::new(text).unwrap()
}

/// The GraphQL requests of that operation, in order.
fn graphql_requests(fake: &FakeGithub, operation: &str) -> Vec<RecordedRequest> {
    fake.requests()
        .into_iter()
        .filter(|request| {
            request.path == "/graphql"
                && request.body.as_ref().map(|body| &body["operationName"])
                    == Some(&Value::from(operation))
        })
        .collect()
}

fn rest_requests(fake: &FakeGithub, path: &str) -> Vec<RecordedRequest> {
    fake.requests()
        .into_iter()
        .filter(|request| request.path == path)
        .collect()
}

/// `(repo, n, title)` of each Item.
fn keys(read: &ScopeRead) -> Vec<(Option<String>, Option<u32>, String)> {
    read.items
        .iter()
        .map(|item| {
            (
                item.repo.as_ref().map(|repo| repo.as_str().to_owned()),
                item.n,
                item.title.clone(),
            )
        })
        .collect()
}

fn item(read: &ScopeRead, n: u32) -> &ScopeItem {
    read.items.iter().find(|item| item.n == Some(n)).unwrap()
}

/// A `gh project item-list` field as `projectItems` hands it on: text, or a number as JS's
/// `String` writes it.
fn listed_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

#[tokio::test]
async fn a_project_scope_reads_every_page_and_maps_fields() {
    let fake = fake_serving(&[ITEMS]);

    let read = read_scope(&client(&fake), &project(None, None))
        .await
        .unwrap();

    // The items of the `gh project item-list` listing of the board.
    let listing = fixture("project-acme-7-items.gh.json").unwrap();
    let expected: Vec<_> = listing["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let priority = entry
                .as_object()
                .unwrap()
                .iter()
                .find(|(key, _)| key.to_lowercase().contains("priority"))
                .and_then(|(_, value)| listed_text(value));
            (
                (entry["content"]["type"] == "Issue")
                    .then(|| entry["content"]["repository"].as_str().unwrap().to_owned()),
                entry["content"]["number"]
                    .as_u64()
                    .map(|n| u32::try_from(n).unwrap()),
                entry["title"].as_str().unwrap().to_owned(),
                listed_text(&entry["status"]),
                priority,
                listed_text(&entry["estimate"]),
            )
        })
        .collect();
    let got: Vec<_> = read
        .items
        .iter()
        .map(|item| {
            (
                item.repo.as_ref().map(|repo| repo.as_str().to_owned()),
                item.n,
                item.title.clone(),
                item.fields.status.clone(),
                item.fields.priority.clone(),
                item.fields.estimate.clone(),
            )
        })
        .collect();
    assert_eq!(got, expected);
    assert_eq!(read.iteration.as_deref(), Some("Iteration 4"));
    assert_eq!(item(&read, 10).item_id.as_deref(), Some("PVTI_acme7_10"));
    let board = read.board.unwrap();
    assert_eq!(board.project_id, "PVT_kwDOAcme7");
    assert_eq!(board.status_field_id, "PVTSSF_acme7_status");
    assert_eq!(
        board.options.get("On Hold").map(String::as_str),
        Some("5bd1e0c2")
    );
    assert_eq!(board.options.len(), 5);
    let pages = graphql_requests(&fake, "ProjectItems");
    let afters: Vec<_> = pages
        .iter()
        .map(|page| page.body.as_ref().unwrap()["variables"]["after"].clone())
        .collect();
    assert_eq!(afters, [Value::Null, Value::from("Y3Vyc29yOjg=")]);
}

#[tokio::test]
async fn a_view_scope_sends_the_view_filter_joined_with_the_query_as_a_variable() {
    let fake = fake_serving(&[ITEMS, "project-acme-7-view-2.graphql.json"]);
    let query = "assignee:\"acme-demo\" $HOME\nlabel:'x' -status:\"On Hold\"";

    let read = read_scope(&client(&fake), &project(Some(query), Some(2)))
        .await
        .unwrap();

    let filter = "iteration:@current -status:Done label:\"needs review\",backend";
    let joined = format!("{filter} {query}");
    let view = graphql_requests(&fake, "ProjectView");
    assert_eq!(view.len(), 1);
    assert_eq!(view[0].body.as_ref().unwrap()["variables"]["view"], 2);
    let pages = graphql_requests(&fake, "ProjectItems");
    assert_eq!(pages.len(), 2);
    for page in &pages {
        let body = page.body.as_ref().unwrap();
        assert_eq!(body["variables"]["query"].as_str(), Some(joined.as_str()));
        let text = body["query"].as_str().unwrap();
        assert!(
            !text.contains("acme-demo") && !text.contains("$HOME"),
            "{text}"
        );
        assert!(!text.contains("needs review"), "{text}");
    }
    assert_eq!(read.items.len(), 16);
}

#[tokio::test]
async fn a_project_scope_without_a_filter_sends_an_empty_query() {
    let fake = fake_serving(&[ITEMS]);

    read_scope(&client(&fake), &project(None, None))
        .await
        .unwrap();

    let pages = graphql_requests(&fake, "ProjectItems");
    assert_eq!(pages[0].body.as_ref().unwrap()["variables"]["query"], "");
}

#[tokio::test]
async fn a_missing_view_is_a_permanent_error_with_the_scripts_words() {
    let fake = fake_serving(&[ITEMS, "project-acme-7-no-view-9.graphql.json"]);

    let failed = read_scope(&client(&fake), &project(None, Some(9))).await;

    assert_eq!(
        failed,
        Err(ReadError::Permanent(
            "no view 9 in project acme/7".to_owned()
        ))
    );
    assert_eq!(
        graphql_requests(&fake, "ProjectItems"),
        Vec::<RecordedRequest>::new()
    );
}

#[tokio::test]
async fn an_epic_scope_reads_one_level_of_sub_issues_and_none_of_theirs() {
    let fake = fake_serving(&["epic-acme-demo-100.graphql.json"]);
    let scope = Source::Epic {
        reference: "acme/demo#100".to_owned(),
    };

    let read = read_scope(&client(&fake), &scope).await.unwrap();

    let demo = Some("acme/demo".to_owned());
    assert_eq!(
        keys(&read),
        [
            (demo.clone(), Some(100), "Billing v2".to_owned()),
            (demo.clone(), Some(101), "Invoices".to_owned()),
            (demo, Some(102), "Payment reminders".to_owned()),
        ]
    );
    assert!(read.items.iter().all(|item| item.item_id.is_none()
        && item.fields.status.is_none()
        && item.fields.priority.is_none()));
    assert_eq!(read.board, None);
}

/// GitHub answers `null` for a sub-issue the token cannot see (one in a private repository);
/// the read skips it.
#[tokio::test]
async fn an_epic_skips_a_sub_issue_the_token_cannot_see() {
    let fake = fake_serving(&["epic-acme-demo-300.graphql.json"]);
    let scope = Source::Epic {
        reference: "acme/demo#300".to_owned(),
    };

    let read = read_scope(&client(&fake), &scope).await.unwrap();

    let demo = Some("acme/demo".to_owned());
    assert_eq!(
        keys(&read),
        [
            (demo.clone(), Some(300), "Exports".to_owned()),
            (demo, Some(301), "Export CSV".to_owned()),
        ]
    );
}

#[tokio::test]
async fn an_epic_over_50_sub_issues_is_a_permanent_error() {
    let fake = fake_serving(&["epic-acme-demo-200.graphql.json"]);
    let scope = Source::Epic {
        reference: "acme/demo#200".to_owned(),
    };

    let failed = read_scope(&client(&fake), &scope).await;

    assert_eq!(
        failed,
        Err(ReadError::Permanent(
            "acme/demo#200 has more than 50 sub-issues; use a project or list scope".to_owned()
        ))
    );
}

#[tokio::test]
async fn a_repo_scope_with_a_label_uses_rest_with_etag_and_drops_prs() {
    let fake = fake_serving(&["repo-acme-api-issues.rest.json"]);
    let client = client(&fake);
    let scope = repo(Some("backend"), None, None);

    let first = read_scope(&client, &scope).await.unwrap();
    let again = read_scope(&client, &scope).await.unwrap();

    let api = Some("acme/api".to_owned());
    let expected = [
        (
            api.clone(),
            Some(5),
            "Rate-limit the public endpoints".to_owned(),
        ),
        (api, Some(8), "Log slow requests".to_owned()),
    ];
    assert_eq!(keys(&first), expected);
    assert_eq!(keys(&again), expected);
    let sent = rest_requests(&fake, ISSUES_PATH);
    assert_eq!(sent.len(), 2, "a page under 100 is the last");
    assert_eq!(
        sent[0].query,
        [
            ("state".to_owned(), "open".to_owned()),
            ("labels".to_owned(), "backend".to_owned()),
            ("per_page".to_owned(), "100".to_owned()),
            ("page".to_owned(), "1".to_owned()),
        ]
    );
    assert_eq!(sent[0].header("if-none-match"), None);
    assert_eq!(
        sent[1].header("if-none-match"),
        fake.etag_for(ISSUES_PATH).as_deref()
    );
    assert!(
        fake.requests()
            .iter()
            .all(|request| request.path != "/graphql")
    );
}

#[tokio::test]
async fn a_repo_scope_with_a_milestone_title_sends_its_number() {
    let fake = fake_serving(&[
        "repo-acme-api-issues.rest.json",
        "repo-acme-api-milestones.rest.json",
    ]);

    let read = read_scope(&client(&fake), &repo(None, Some("V1.2"), None))
        .await
        .unwrap();

    assert_eq!(read.items.len(), 2);
    let milestones = rest_requests(&fake, "/repos/acme/api/milestones");
    assert_eq!(milestones[0].query_param("state"), Some("all"));
    let sent = rest_requests(&fake, ISSUES_PATH);
    assert_eq!(sent[0].query_param("milestone"), Some("3"));
    assert_eq!(sent[0].query_param("labels"), None);
}

#[tokio::test]
async fn a_repo_scope_with_a_milestone_number_sends_it_as_is() {
    let fake = fake_serving(&["repo-acme-api-issues.rest.json"]);

    read_scope(&client(&fake), &repo(None, Some("3"), None))
        .await
        .unwrap();

    assert_eq!(
        rest_requests(&fake, "/repos/acme/api/milestones"),
        Vec::<RecordedRequest>::new()
    );
    let sent = rest_requests(&fake, ISSUES_PATH);
    assert_eq!(sent[0].query_param("milestone"), Some("3"));
}

#[tokio::test]
async fn a_repo_scope_with_an_unknown_milestone_is_a_permanent_error() {
    let fake = fake_serving(&[
        "repo-acme-api-issues.rest.json",
        "repo-acme-api-milestones.rest.json",
    ]);

    let failed = read_scope(&client(&fake), &repo(None, Some("v9"), None)).await;

    assert_eq!(
        failed,
        Err(ReadError::Permanent(
            "no milestone \"v9\" in acme/api".to_owned()
        ))
    );
    assert_eq!(
        rest_requests(&fake, ISSUES_PATH),
        Vec::<RecordedRequest>::new()
    );
}

#[tokio::test]
async fn a_repo_scope_with_a_search_uses_graphql_search() {
    let fake = fake_serving(&["search-acme-api.graphql.json"]);

    let read = read_scope(&client(&fake), &repo(None, None, Some("slow OR rate")))
        .await
        .unwrap();

    let api = Some("acme/api".to_owned());
    assert_eq!(
        keys(&read),
        [
            (
                api.clone(),
                Some(5),
                "Rate-limit the public endpoints".to_owned()
            ),
            (api, Some(8), "Log slow requests".to_owned()),
        ]
    );
    let sent = graphql_requests(&fake, "SearchIssues");
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].body.as_ref().unwrap()["variables"]["query"],
        "repo:acme/api is:issue is:open slow OR rate"
    );
    assert_eq!(
        rest_requests(&fake, ISSUES_PATH),
        Vec::<RecordedRequest>::new()
    );
}

/// A search's text can name another repository (`slow OR repo:globex/api`): a hit outside
/// the scope's repository is not the scope's, and is dropped.
#[tokio::test]
async fn a_search_hit_in_another_repository_is_dropped() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut recorded = fixture("search-acme-api.graphql.json").unwrap();
    let nodes = recorded["responses"][0]["body"]["data"]["search"]["nodes"]
        .as_array_mut()
        .unwrap();
    nodes.insert(
        1,
        serde_json::json!({"__typename": "Issue", "number": 3, "title": "Cache the session",
            "state": "OPEN", "url": "https://github.com/globex/api/issues/3",
            "repository": {"nameWithOwner": "globex/api"}}),
    );
    let file = dir.path().join("search-globex.graphql.json");
    std::fs::write(&file, recorded.to_string()).unwrap();
    let fake = FakeGithub::start().unwrap();
    fake.serve_file(&file).unwrap();

    let read = read_scope(
        &client(&fake),
        &repo(None, None, Some("slow OR repo:globex/api")),
    )
    .await
    .unwrap();

    let found: Vec<(Option<String>, Option<u32>)> = keys(&read)
        .into_iter()
        .map(|(repo, n, _)| (repo, n))
        .collect();
    let api = Some("acme/api".to_owned());
    assert_eq!(found, [(api.clone(), Some(5)), (api, Some(8))]);
}

#[tokio::test]
async fn a_search_with_a_label_searches_for_the_label_too() {
    let fake = fake_serving(&["search-acme-api.graphql.json"]);

    read_scope(
        &client(&fake),
        &repo(Some("needs review"), Some("v1.2"), Some("slow")),
    )
    .await
    .unwrap();

    let sent = graphql_requests(&fake, "SearchIssues");
    assert_eq!(
        sent[0].body.as_ref().unwrap()["variables"]["query"],
        "repo:acme/api is:issue is:open label:\"needs review\" milestone:\"v1.2\" slow"
    );
}

#[tokio::test]
async fn a_list_scope_reads_nothing_and_titles_each_item_by_its_ref() {
    let fake = FakeGithub::start().unwrap();
    let scope = Source::List {
        refs: vec!["acme/demo#17".to_owned(), "acme/api#5".to_owned()],
    };

    let read = read_scope(&client(&fake), &scope).await.unwrap();

    assert_eq!(
        keys(&read),
        [
            (
                Some("acme/demo".to_owned()),
                Some(17),
                "acme/demo#17".to_owned()
            ),
            (
                Some("acme/api".to_owned()),
                Some(5),
                "acme/api#5".to_owned()
            ),
        ]
    );
    assert_eq!(fake.requests(), Vec::<RecordedRequest>::new());
}

#[tokio::test]
async fn read_issues_keeps_resolved_aliases_when_one_errors() {
    let fake = fake_serving(&[
        "issues-acme-demo.graphql.json",
        "issues-acme-api.graphql.json",
    ]);
    let client = client(&fake);
    let scope = Source::List {
        refs: vec![
            "acme/demo#17".to_owned(),
            "acme/demo#24".to_owned(),
            "acme/api#5".to_owned(),
            "acme/demo#17".to_owned(),
        ],
    };
    let read = read_scope(&client, &scope).await.unwrap();

    let issues = read_issues(&client, &read.items).await.unwrap();

    let key = |repo: &str, number| IssueKey {
        repo: repo_name(repo),
        number,
    };
    assert_eq!(issues.len(), 3);
    assert_eq!(
        issues[&key("acme/demo", 17)].as_ref().unwrap().title,
        "Store audit entries"
    );
    assert_eq!(issues[&key("acme/demo", 24)], None);
    assert_eq!(
        issues[&key("acme/api", 5)].as_ref().unwrap().title,
        "Rate-limit the public endpoints"
    );
    let sent = graphql_requests(&fake, "ReadIssues");
    assert_eq!(sent.len(), 2, "one query per repository");
    let demo = sent
        .iter()
        .map(|request| &request.body.as_ref().unwrap()["variables"])
        .find(|variables| variables["name"] == "demo")
        .unwrap();
    assert_eq!(
        demo,
        &serde_json::json!({ "owner": "acme", "name": "demo", "i17": 17, "i24": 24 })
    );
}

#[tokio::test]
async fn a_label_with_quotes_dollar_backticks_and_a_newline_reaches_github_byte_for_byte() {
    let fake = fake_serving(&["repo-acme-api-issues.rest.json"]);
    let label = "say \"hi\" & 'bye' $(whoami) `id` 100%\nnext+line";

    read_scope(&client(&fake), &repo(Some(label), None, None))
        .await
        .unwrap();

    let sent = rest_requests(&fake, ISSUES_PATH);
    assert_eq!(sent[0].query_param("labels"), Some(label));
}

#[tokio::test]
async fn a_rate_limited_read_waits_with_the_clients_state() {
    let fake = fake_serving(&[ITEMS]);
    fake.set_remaining(FakeResource::Graphql, 0);
    let client = client(&fake);

    let failed = read_scope(&client, &project(None, None)).await;

    let Err(ReadError::Wait(state)) = failed else {
        panic!("{failed:?}");
    };
    assert!(
        matches!(&state, GithubState::Limited { resource, .. } if resource == "graphql"),
        "{state:?}"
    );
    assert_eq!(state, *client.state().borrow());
}

#[tokio::test]
async fn move_status_under_the_write_guard_sends_nothing() {
    let fake = fake_serving(&[ITEMS]);

    let moved = move_status(
        &guarded(&fake),
        "PVT_kwDOAcme7",
        "PVTI_acme7_15",
        "PVTSSF_acme7_status",
        "5bd1e0c2",
    )
    .await;

    assert_eq!(moved, Ok(MoveOutcome::Guarded));
    assert_eq!(fake.requests(), Vec::<RecordedRequest>::new());
    assert_eq!(fake.mutations(), Vec::<Value>::new());
}

#[tokio::test]
async fn move_status_moves_the_fakes_card() {
    let fake = fake_serving(&[ITEMS]);
    let client = client(&fake);
    let before = read_scope(&client, &project(None, None)).await.unwrap();
    let board = before.board.clone().unwrap();
    let card = item(&before, 15);
    assert_eq!(card.fields.status.as_deref(), Some("Todo"));

    let moved = move_status(
        &client,
        &board.project_id,
        card.item_id.as_deref().unwrap(),
        &board.status_field_id,
        &board.options["On Hold"],
    )
    .await;

    assert_eq!(moved, Ok(MoveOutcome::Moved));
    let after = read_scope(&client, &project(None, None)).await.unwrap();
    assert_eq!(item(&after, 15).fields.status.as_deref(), Some("On Hold"));
    assert_eq!(fake.mutations().len(), 1);
}

/// Ruling R25: the issue's own project items name its card and its board, so a reader that
/// holds no card of it moves it: the move lands on the board's card.
#[tokio::test]
async fn issue_cards_name_the_issues_card_and_its_board() {
    let fake = fake_serving(&[ITEMS, "issues-acme-demo.graphql.json"]);
    let client = client(&fake);
    let key = IssueKey {
        repo: repo_name("acme/demo"),
        number: 15,
    };

    let cards = issue_cards(&client, &key, CallKind::UserRead)
        .await
        .unwrap();

    assert_eq!(cards.len(), 1, "{cards:?}");
    let card = &cards[0];
    assert_eq!(card.card, "PVTI_acme7_15");
    assert_eq!(card.board.project_id, "PVT_kwDOAcme7");
    assert_eq!(card.board.status_field_id, "PVTSSF_acme7_status");
    let moved = move_status(
        &client,
        &card.board.project_id,
        &card.card,
        &card.board.status_field_id,
        &card.board.options["Done"],
    )
    .await;
    assert_eq!(moved, Ok(MoveOutcome::Moved));
    let after = read_scope(&client, &project(None, None)).await.unwrap();
    assert_eq!(item(&after, 15).fields.status.as_deref(), Some("Done"));
}

/// Ruling R25-b: a card the fake puts on another board is listed after the served board's.
#[tokio::test]
async fn issue_cards_list_a_card_on_another_board() {
    let fake = fake_serving(&[ITEMS, "issues-acme-demo.graphql.json"]);
    fake.add_card("acme/demo#15", "PVTI_b_15", "PVT_b", &["Todo", "Done"])
        .unwrap();
    let key = IssueKey {
        repo: repo_name("acme/demo"),
        number: 15,
    };

    let cards = issue_cards(&client(&fake), &key, CallKind::UserRead)
        .await
        .unwrap();

    let ids: Vec<(&str, &str)> = cards
        .iter()
        .map(|card| (card.card.as_str(), card.board.project_id.as_str()))
        .collect();
    assert_eq!(
        ids,
        [("PVTI_acme7_15", "PVT_kwDOAcme7"), ("PVTI_b_15", "PVT_b")]
    );
    assert_eq!(cards[1].board.options["Done"], "PVT_b-Done");
}

/// Ruling R25 under the write guard: the cards' read goes out (a read), and the move on the
/// card it found is held, nothing applied.
#[tokio::test]
async fn under_the_write_guard_the_cards_read_and_the_move_is_held() {
    let fake = fake_serving(&[ITEMS, "issues-acme-demo.graphql.json"]);
    let guarded = guarded(&fake);
    let key = IssueKey {
        repo: repo_name("acme/demo"),
        number: 15,
    };

    let cards = issue_cards(&guarded, &key, CallKind::UserRead)
        .await
        .unwrap();
    let card = &cards[0];
    let moved = move_status(
        &guarded,
        &card.board.project_id,
        &card.card,
        &card.board.status_field_id,
        &card.board.options["Done"],
    )
    .await;

    assert_eq!(card.card, "PVTI_acme7_15");
    assert_eq!(moved, Ok(MoveOutcome::Guarded));
    assert_eq!(graphql_requests(&fake, "IssueCards").len(), 1);
    assert_eq!(fake.mutations(), Vec::<Value>::new());
}

/// An issue on no board has no card; one the token cannot see is a permanent error.
#[tokio::test]
async fn an_issue_on_no_board_has_no_cards() {
    let fake = fake_serving(&[ITEMS, "issues-acme-demo.graphql.json"]);
    let key = |number| IssueKey {
        repo: repo_name("acme/demo"),
        number,
    };

    let off_the_board = issue_cards(&client(&fake), &key(101), CallKind::UserRead).await;
    let unseen = issue_cards(&client(&fake), &key(999), CallKind::UserRead).await;

    assert_eq!(off_the_board, Ok(Vec::new()));
    assert!(matches!(unseen, Err(ReadError::Permanent(_))), "{unseen:?}");
}

#[tokio::test]
async fn moving_an_unknown_card_is_a_permanent_error() {
    let fake = fake_serving(&[ITEMS]);

    let moved = move_status(
        &client(&fake),
        "PVT_kwDOAcme7",
        "PVTI_nope",
        "PVTSSF_acme7_status",
        "5bd1e0c2",
    )
    .await;

    let Err(ReadError::Permanent(reason)) = &moved else {
        panic!("{moved:?}");
    };
    assert!(reason.contains("PVTI_nope"), "{reason}");
}

/// Ruling B-T10e: the poll's reaction reads with `CallKind::Probe`, so at the reserve it is
/// held back unsent (a wait until the reset), while a user's read still goes out.
#[tokio::test]
async fn a_probe_read_is_held_back_at_the_reserve_and_a_user_read_goes_out() {
    let fake = fake_serving(&[
        ITEMS,
        "issues-acme-demo.graphql.json",
        "rating-facts-acme-demo.graphql.json",
    ]);
    let client = client(&fake);
    let key = IssueKey {
        repo: repo_name("acme/demo"),
        number: 17,
    };
    // The answer's headers leave the budget at the reserve: 1000 of 5000.
    fake.set_remaining(FakeResource::Graphql, 1001);
    read_issues_of(&client, std::slice::from_ref(&key), CallKind::UserRead)
        .await
        .unwrap();
    let sent = fake.requests().len();

    let issues = read_issues_of(&client, std::slice::from_ref(&key), CallKind::Probe).await;
    let scope = read_scope_as(&client, &project(None, None), CallKind::Probe).await;
    let facts = read_rating_facts(&client, &key, &[], None, CallKind::Probe).await;
    let held_back = fake.requests().len();
    let user = read_rating_facts(&client, &key, &[], None, CallKind::UserRead).await;

    for (what, refused) in [
        ("issues", issues.err()),
        ("scope", scope.err()),
        ("facts", facts.err()),
    ] {
        assert!(
            matches!(refused, Some(ReadError::Wait(GithubState::Limited { .. }))),
            "{what}: {refused:?}"
        );
    }
    assert_eq!(held_back, sent, "nothing sent at the reserve");
    assert!(user.is_ok(), "{user:?}");
    assert_eq!(fake.requests().len(), sent + 1, "the user's read went out");
}

/// A project item without a Status is probed by its issue's state, so its closing still
/// changes its line.
#[tokio::test]
async fn a_project_item_without_a_status_is_probed_by_its_issues_state() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut recorded = fixture(ITEMS).unwrap();
    for response in recorded["responses"].as_array_mut().unwrap() {
        let nodes = response["body"]["data"]["repositoryOwner"]["projectV2"]["items"]["nodes"]
            .as_array_mut()
            .unwrap();
        for node in nodes
            .iter_mut()
            .filter(|node| node["id"] == "PVTI_acme7_17")
        {
            node["fieldValues"]["nodes"]
                .as_array_mut()
                .unwrap()
                .retain(|value| value["field"]["name"] != "Status");
        }
    }
    let file = dir.path().join("project-no-status.graphql.json");
    std::fs::write(&file, recorded.to_string()).unwrap();
    let fake = FakeGithub::start().unwrap();
    fake.serve_file(&file).unwrap();

    let probe = probe_scope(&client(&fake), &project(None, None), &[])
        .await
        .unwrap();

    let line = |n: u32| {
        probe.0[&ProbeKey::Item(IssueKey {
            repo: repo_name("acme/demo"),
            number: n,
        })]
            .clone()
    };
    assert_eq!(line(17).status.as_deref(), Some("OPEN"));
    assert_eq!(line(16).status.as_deref(), Some("Todo"), "a Status wins");
    assert!(line(17).updated_at.is_some());
}

// --- the review search (the Review desk) ------------------------------------------------------

/// A fake serving the Review desk's PRs: `acme/api` 480 (dependabot's), 482 and 483 (another
/// reviewer's), `acme/web-app` 75 (a fork's), 76 (closed) and 77 (a draft).
fn reviews_fake() -> FakeGithub {
    let fake = FakeGithub::start().unwrap();
    fake.serve_dir(&testkit::github::reviews_fixtures_dir())
        .unwrap();
    fake
}

fn hits(read: &ScopeRead) -> Vec<(String, u32, String, bool, bool, Option<bool>)> {
    read.items
        .iter()
        .map(|item| {
            let hit = item.review.as_ref().unwrap();
            (
                hit.repo.as_str().to_owned(),
                hit.n,
                hit.author.clone(),
                hit.author_is_bot,
                hit.draft,
                hit.head_in_fork,
            )
        })
        .collect()
}

/// Every open PR that asks the viewer, in any repository, newest first: a bot keeps that it
/// is one, a fork's head says so, a draft is kept; a PR that asks someone else, or is closed,
/// is not listed. The search text goes as a variable.
#[tokio::test]
async fn review_requests_reads_prs_across_repositories() {
    let fake = reviews_fake();

    let read = read_scope(&client(&fake), &Source::Reviews {})
        .await
        .unwrap();

    let api = "acme/api".to_owned();
    let web = "acme/web-app".to_owned();
    assert_eq!(
        hits(&read),
        [
            (
                api.clone(),
                480,
                "dependabot[bot]".to_owned(),
                true,
                false,
                Some(false)
            ),
            (api, 482, "teammate-a".to_owned(), false, false, Some(false)),
            (
                web.clone(),
                75,
                "teammate-b".to_owned(),
                false,
                false,
                Some(true)
            ),
            (web, 77, "teammate-a".to_owned(), false, true, Some(false)),
        ]
    );
    let first = &read.items[0];
    assert_eq!(first.title, "Bump lodash from 4.17.20 to 4.17.21");
    assert_eq!(first.review.as_ref().unwrap().head.len(), 40);
    let sent = graphql_requests(&fake, "ReviewRequests");
    assert_eq!(sent.len(), 1);
    let variables = &sent[0].body.as_ref().unwrap()["variables"];
    assert_eq!(
        variables["query"],
        "is:pr is:open review-requested:@me archived:false"
    );
    assert_eq!(variables["first"], 100);
    assert!(
        !sent[0].body.as_ref().unwrap()["query"]
            .as_str()
            .unwrap()
            .contains("review-requested"),
        "the search text is a variable"
    );
}

/// A node of the search that is no PR (an issue) is no review hit.
#[tokio::test]
async fn an_issue_node_of_the_search_is_dropped() {
    let fake = reviews_fake();
    let page = serde_json::json!({"data": {"search": {
        "issueCount": 2, "pageInfo": {"hasNextPage": false, "endCursor": null},
        "nodes": [
            {"__typename": "Issue"},
            {"__typename": "PullRequest", "number": 482, "title": "Add retry to the export job",
             "createdAt": "2026-12-07T08:43:16Z", "repository": {"nameWithOwner": "acme/api"},
             "headRefOid": "4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a", "baseRefName": "main",
             "isDraft": false, "isCrossRepository": false,
             "author": {"__typename": "User", "login": "teammate-a"}}]}}});
    fake.next_status_on("ReviewRequests", 200, page.to_string());

    let read = read_scope(&client(&fake), &Source::Reviews {})
        .await
        .unwrap();

    let numbers: Vec<u32> = read.items.iter().filter_map(|item| item.n).collect();
    assert_eq!(numbers, [482]);
}

/// A search that did not read every page is a wait: an incomplete listing would read as PRs
/// that left it. Here the first page says there is more, and the budget runs out before it.
#[tokio::test]
async fn an_incomplete_search_is_a_wait() {
    let fake = reviews_fake();
    let page = serde_json::json!({"data": {"search": {
        "issueCount": 101, "pageInfo": {"hasNextPage": true, "endCursor": "c100"},
        "nodes": [{"__typename": "PullRequest", "number": 482,
             "title": "Add retry to the export job", "createdAt": "2026-12-07T08:43:16Z",
             "repository": {"nameWithOwner": "acme/api"},
             "headRefOid": "4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a", "baseRefName": "main",
             "isDraft": false, "isCrossRepository": false,
             "author": {"__typename": "User", "login": "teammate-a"}}]}}});
    fake.next_status_on("ReviewRequests", 200, page.to_string());
    fake.set_remaining(FakeResource::Graphql, 0);

    let read = read_scope(&client(&fake), &Source::Reviews {}).await;

    assert!(matches!(read, Err(ReadError::Wait(_))), "{read:?}");
}

/// The viewer's own review drops the request (GitHub's rule), so the PR leaves the search.
#[tokio::test]
async fn a_review_by_the_viewer_drops_the_pr_from_the_search() {
    let fake = reviews_fake();
    fake.add_review("acme/api", 482, "acme-demo", "COMMENTED")
        .unwrap();

    let read = read_scope(&client(&fake), &Source::Reviews {})
        .await
        .unwrap();

    let numbers: Vec<u32> = read.items.iter().filter_map(|item| item.n).collect();
    assert_eq!(numbers, [480, 75, 77]);
}

/// The probe of a Reviews batch is the search: one line per PR, keyed by its review item, the
/// head and the draft state.
#[tokio::test]
async fn the_probe_of_a_reviews_batch_is_one_line_per_hit() {
    let fake = reviews_fake();

    let probe = probe_scope(&client(&fake), &Source::Reviews {}, &[])
        .await
        .unwrap();

    let line = &probe.0[&ProbeKey::Review {
        item: jarvis_engine::domain::ItemId::new("acme-web-app-77").unwrap(),
        number: 77,
    }];
    assert_eq!(
        line.status.as_deref(),
        Some("7777777777777777777777777777777777777777 draft")
    );
    assert_eq!(line.updated_at, None);
    assert_eq!(probe.0.len(), 4);
}
