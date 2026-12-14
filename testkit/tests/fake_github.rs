//! The fake GitHub, driven over plain HTTP/1.1 the way the engine's client and e2e-app see it.

#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use testkit::github::{
    FakeGithub, IssueComment, IssueEdit, IssueState, Resource, ScenarioError, fixture,
    reviews_fixtures_dir,
};

/// One HTTP answer, read whole (`Connection: close`).
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap()
    }

    fn remaining(&self) -> u64 {
        self.header("x-ratelimit-remaining")
            .unwrap()
            .parse()
            .unwrap()
    }
}

fn send(base: &str, method: &str, target: &str, headers: &[(&str, &str)], body: &str) -> Reply {
    let address = base.strip_prefix("http://").unwrap();
    let mut stream = TcpStream::connect(address).unwrap();
    let mut request = format!(
        "{method} {target} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (name, value) in headers {
        write!(request, "{name}: {value}\r\n").unwrap();
    }
    request.push_str("\r\n");
    request.push_str(body);
    stream.write_all(request.as_bytes()).unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    reply_of(&raw)
}

/// One HTTP/1.1 answer read whole: the status line, the headers and the body.
fn reply_of(raw: &str) -> Reply {
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    let mut lines = head.lines();
    let status = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers = lines
        .map(|line| {
            let (name, value) = line.split_once(':').unwrap();
            (name.trim().to_owned(), value.trim().to_owned())
        })
        .collect();
    Reply {
        status,
        headers,
        body: body.to_owned(),
    }
}

fn get(fake: &FakeGithub, target: &str, headers: &[(&str, &str)]) -> Reply {
    send(fake.url(), "GET", target, headers, "")
}

fn graphql(fake: &FakeGithub, operation: &str, query: &str, variables: &Value) -> Reply {
    let body = json!({ "query": query, "operationName": operation, "variables": variables });
    send(
        fake.url(),
        "POST",
        "/graphql",
        &[
            ("Authorization", "Bearer acme-token"),
            ("Content-Type", "application/json"),
        ],
        &body.to_string(),
    )
}

const PROJECT_ITEMS: &str = "query ProjectItems($owner: String!, $number: Int!, $query: String, $after: String) { rateLimit { cost remaining resetAt } }";

fn first_page() -> Value {
    json!({ "owner": "acme", "number": 7, "query": "", "after": null })
}

fn item<'a>(page: &'a Value, id: &str) -> &'a Value {
    page["data"]["repositoryOwner"]["projectV2"]["items"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id)
        .unwrap()
}

fn field_value<'a>(item: &'a Value, field: &str) -> Option<&'a Value> {
    item["fieldValues"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["field"]["name"] == field)
}

#[test]
fn rest_304_on_matching_etag_keeps_remaining() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();

    let first = get(
        &fake,
        "/repos/acme/api/issues?state=open&labels=backend",
        &[],
    );
    let etag = fake.etag_for("/repos/acme/api/issues").unwrap();
    let again = get(
        &fake,
        "/repos/acme/api/issues?state=open&labels=backend",
        &[("If-None-Match", &etag)],
    );

    assert_eq!(first.status, 200);
    assert_eq!(first.header("etag"), Some(etag.as_str()));
    assert_eq!(first.json().as_array().unwrap().len(), 3);
    assert_eq!(again.status, 304);
    assert_eq!(again.body, "");
    assert_eq!(again.remaining(), first.remaining());
    assert_eq!(again.header("x-ratelimit-resource"), Some("core"));
}

#[test]
fn a_secondary_limit_answers_403_with_retry_after_once() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();
    fake.next_secondary_limit(Some(7));

    let limited = graphql(&fake, "ProjectItems", PROJECT_ITEMS, &first_page());
    let after = graphql(&fake, "ProjectItems", PROJECT_ITEMS, &first_page());

    assert_eq!(limited.status, 403);
    assert_eq!(limited.header("retry-after"), Some("7"));
    assert!(
        limited.json()["message"]
            .as_str()
            .unwrap()
            .contains("secondary rate limit")
    );
    assert_eq!(limited.remaining(), 5000);
    assert_eq!(after.status, 200);
    assert_eq!(after.header("retry-after"), None);
}

#[test]
fn a_secondary_limit_without_retry_after_has_no_header() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    fake.next_secondary_limit(None);

    let limited = get(&fake, "/repos/acme/api/issues", &[]);

    assert_eq!(limited.status, 403);
    assert_eq!(limited.header("retry-after"), None);
}

#[test]
fn a_secondary_limit_can_answer_429_with_retry_after_and_the_rate_headers() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    fake.next_secondary_limit_with_status(429, Some(2));

    let limited = get(&fake, "/repos/acme/api/issues", &[]);
    let after = get(&fake, "/repos/acme/api/issues", &[]);

    assert_eq!(limited.status, 429);
    assert_eq!(limited.header("retry-after"), Some("2"));
    assert_eq!(limited.header("x-ratelimit-resource"), Some("core"));
    assert_eq!(after.status, 200);
}

#[test]
fn remaining_zero_answers_403_primary_with_reset() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    let open = get(&fake, "/repos/acme/api/issues", &[]);
    fake.set_remaining(Resource::Core, 0);

    let exhausted = get(&fake, "/repos/acme/api/issues", &[]);

    assert_eq!(exhausted.status, 403);
    assert_eq!(exhausted.remaining(), 0);
    assert_eq!(exhausted.header("x-ratelimit-used"), Some("5000"));
    assert_eq!(
        exhausted.header("x-ratelimit-reset"),
        open.header("x-ratelimit-reset")
    );
    assert!(
        exhausted.json()["message"]
            .as_str()
            .unwrap()
            .starts_with("API rate limit exceeded")
    );
}

#[test]
fn graphql_exhaustion_answers_200_with_a_rate_limited_error() {
    // GitHub's GraphQL docs: past the primary limit "the response status will still be 200,
    // but you will receive an error message", with x-ratelimit-remaining 0.
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();
    fake.set_remaining(Resource::Graphql, 0);

    let exhausted = graphql(&fake, "ProjectItems", PROJECT_ITEMS, &first_page());

    assert_eq!(exhausted.status, 200);
    assert_eq!(exhausted.remaining(), 0);
    assert_eq!(exhausted.header("x-ratelimit-resource"), Some("graphql"));
    assert_eq!(exhausted.json()["errors"][0]["type"], "RATE_LIMITED");
    assert_eq!(exhausted.json().get("data"), None);
}

#[test]
fn every_graphql_answer_carries_the_live_budget() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();
    fake.set_remaining(Resource::Graphql, 1200);

    let page = graphql(&fake, "ProjectItems", PROJECT_ITEMS, &first_page());
    let budget = graphql(
        &fake,
        "RateLimit",
        "query RateLimit { rateLimit { cost remaining resetAt limit used } }",
        &json!({}),
    );
    let rest = get(&fake, "/rate_limit", &[]);

    assert_eq!(page.remaining(), 1199);
    assert_eq!(page.json()["data"]["rateLimit"]["remaining"], 1199);
    assert_eq!(page.json()["data"]["rateLimit"]["cost"], 1);
    assert_eq!(budget.json()["data"]["rateLimit"]["remaining"], 1198);
    assert_eq!(budget.json()["data"]["rateLimit"]["used"], 3802);
    assert_eq!(rest.json()["resources"]["graphql"]["remaining"], 1198);
    assert_eq!(rest.json()["resources"]["core"]["remaining"], 5000);
}

#[test]
fn a_status_mutation_changes_the_next_read() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();
    let before = graphql(&fake, "ProjectItems", PROJECT_ITEMS, &first_page()).json();
    let project = &before["data"]["repositoryOwner"]["projectV2"];
    let on_hold = project["field"]["options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|option| option["name"] == "On Hold")
        .unwrap()["id"]
        .clone();
    let variables = json!({
        "projectId": project["id"],
        "itemId": "PVTI_acme7_15",
        "fieldId": project["field"]["id"],
        "optionId": on_hold,
    });

    let moved = graphql(
        &fake,
        "MoveStatus",
        "mutation MoveStatus($projectId: ID!, $itemId: ID!, $fieldId: ID!, $optionId: String!) { updateProjectV2ItemFieldValue(input: {projectId: $projectId, itemId: $itemId, fieldId: $fieldId, value: {singleSelectOptionId: $optionId}}) { projectV2Item { id } } }",
        &variables,
    );
    let after = graphql(&fake, "ProjectItems", PROJECT_ITEMS, &first_page()).json();

    let status = |page: &Value| field_value(item(page, "PVTI_acme7_15"), "Status").cloned();
    assert_eq!(status(&before).unwrap()["name"], "Todo");
    assert_eq!(
        moved.json()["data"]["updateProjectV2ItemFieldValue"]["projectV2Item"]["id"],
        "PVTI_acme7_15"
    );
    assert_eq!(status(&after).unwrap()["name"], "On Hold");
    assert_eq!(status(&after).unwrap()["optionId"], on_hold);
    let mutations = fake.mutations();
    assert_eq!(mutations.len(), 1);
    assert_eq!(mutations[0]["variables"], variables);
}

/// Plan 2C Task 12: `e2e-app` reads what the fake was sent and applied over HTTP, as the
/// engine's tests read [`FakeGithub::requests`] and [`FakeGithub::mutations`]: each request's
/// `operationName` (a REST one's `null`) in order, and the applied mutations' bodies. The
/// readout itself is not recorded.
#[test]
fn the_recorded_endpoint_lists_the_operations_and_the_applied_mutations() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();
    let variables = json!({ "projectId": "PVT_kwDOAcme7", "itemId": "PVTI_acme7_15", "fieldId": "PVTSSF_acme7_status", "optionId": "5bd1e0c2" });
    graphql(&fake, "ProjectItems", PROJECT_ITEMS, &first_page());
    graphql(
        &fake,
        "MoveStatus",
        "mutation MoveStatus { __typename }",
        &variables,
    );
    graphql(
        &fake,
        "MoveStatus",
        "mutation MoveStatus { __typename }",
        &json!({ "projectId": "PVT_kwDOAcme7", "itemId": "PVTI_nope", "fieldId": "PVTSSF_acme7_status", "optionId": "5bd1e0c2" }),
    );
    get(&fake, "/repos/acme/api/issues", &[]);

    let recorded = send(fake.url(), "GET", "/_fake/recorded", &[], "");
    let again = send(fake.url(), "GET", "/_fake/recorded", &[], "");

    assert_eq!(recorded.status, 200);
    assert_eq!(
        recorded.json()["operations"],
        json!(["ProjectItems", "MoveStatus", "MoveStatus", null])
    );
    let mutations = recorded.json()["mutations"].clone();
    assert_eq!(mutations.as_array().map(Vec::len), Some(1), "{mutations}");
    assert_eq!(mutations[0]["operationName"], "MoveStatus");
    assert_eq!(mutations[0]["variables"], variables);
    assert_eq!(again.json(), recorded.json(), "the readout is not recorded");
    assert_eq!(fake.requests().len(), 4);
}

#[test]
fn a_mutation_of_an_unknown_item_is_a_not_found_error() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();

    let refused = graphql(
        &fake,
        "MoveStatus",
        "mutation MoveStatus { __typename }",
        &json!({ "projectId": "PVT_kwDOAcme7", "itemId": "PVTI_nope", "fieldId": "PVTSSF_acme7_status", "optionId": "5bd1e0c2" }),
    );

    assert_eq!(refused.status, 200);
    assert_eq!(refused.json()["errors"][0]["type"], "NOT_FOUND");
    assert_eq!(
        refused.json()["data"]["updateProjectV2ItemFieldValue"],
        Value::Null
    );
}

#[test]
fn graphql_dispatches_on_operation_name() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();
    fake.serve_fixture("project-acme-7-view-2.graphql.json")
        .unwrap();

    // The query text names another operation: only operationName counts.
    let view = graphql(
        &fake,
        "ProjectView",
        PROJECT_ITEMS,
        &json!({ "owner": "acme", "number": 7, "view": 2 }),
    );
    let unnamed = send(
        fake.url(),
        "POST",
        "/graphql",
        &[("Content-Type", "application/json")],
        &json!({ "query": PROJECT_ITEMS, "variables": first_page() }).to_string(),
    );
    let unknown = graphql(&fake, "NoSuchOperation", PROJECT_ITEMS, &json!({}));

    assert_eq!(
        view.json()["data"]["repositoryOwner"]["projectV2"]["view"]["number"],
        2
    );
    assert_eq!(unnamed.status, 400);
    assert_eq!(unknown.status, 501);
}

#[test]
fn project_items_page_on_the_after_variable() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();

    let first = graphql(&fake, "ProjectItems", PROJECT_ITEMS, &first_page()).json();
    let info = &first["data"]["repositoryOwner"]["projectV2"]["items"]["pageInfo"];
    let second = graphql(
        &fake,
        "ProjectItems",
        PROJECT_ITEMS,
        &json!({ "owner": "acme", "number": 7, "query": "", "after": info["endCursor"] }),
    )
    .json();

    assert_eq!(info["hasNextPage"], true);
    assert_eq!(
        second["data"]["repositoryOwner"]["projectV2"]["items"]["pageInfo"]["hasNextPage"],
        false
    );
    assert_ne!(
        first["data"]["repositoryOwner"]["projectV2"]["items"]["nodes"][0]["id"],
        second["data"]["repositoryOwner"]["projectV2"]["items"]["nodes"][0]["id"]
    );
}

#[test]
fn read_issues_answers_partial_data_with_errors_per_repository() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("issues-acme-demo.graphql.json").unwrap();
    fake.serve_fixture("issues-acme-api.graphql.json").unwrap();
    let query = "query ReadIssues($owner: String!, $name: String!) { rateLimit { cost } }";

    let demo = graphql(
        &fake,
        "ReadIssues",
        query,
        &json!({ "owner": "acme", "name": "demo", "i24": 24 }),
    )
    .json();
    let api = graphql(
        &fake,
        "ReadIssues",
        query,
        &json!({ "owner": "acme", "name": "api", "i5": 5 }),
    )
    .json();

    assert_eq!(demo["data"]["repository"]["i24"], Value::Null);
    assert_eq!(demo["data"]["repository"]["i17"]["number"], 17);
    assert_eq!(demo["errors"][0]["path"], json!(["repository", "i24"]));
    assert_eq!(api["data"]["repository"]["i5"]["number"], 5);
}

#[test]
fn requests_are_recorded_with_the_decoded_query() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();

    get(
        &fake,
        "/repos/acme/api/issues?state=open&labels=won%27t%20fix%20%24%28x%29%0A%60y%60",
        &[("Authorization", "Bearer acme-token")],
    );

    let requests = fake.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "GET");
    assert_eq!(requests[0].path, "/repos/acme/api/issues");
    assert_eq!(
        requests[0].query_param("labels"),
        Some("won't fix $(x)\n`y`")
    );
    assert_eq!(
        requests[0].header("authorization"),
        Some("Bearer acme-token")
    );
}

#[test]
fn next_status_answers_its_raw_body_once() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    fake.next_status(502, "<html><body>Bad gateway</body></html>");

    let failed = get(&fake, "/repos/acme/api/issues", &[]);
    let after = get(&fake, "/repos/acme/api/issues", &[]);

    assert_eq!(failed.status, 502);
    assert_eq!(failed.body, "<html><body>Bad gateway</body></html>");
    assert!(failed.header("x-ratelimit-remaining").is_some());
    assert_eq!(after.status, 200);
}

/// The two recorded forms of project acme/7 are one board: the `gh project item-list` listing
/// and the GraphQL pages.
#[test]
fn the_gh_listing_and_the_graphql_pages_are_one_board() {
    let listing = fixture("project-acme-7-items.gh.json").unwrap();
    let pages = fixture("project-acme-7-items.graphql.json").unwrap();
    let nodes: Vec<&Value> = pages["responses"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|page| {
            page["body"]["data"]["repositoryOwner"]["projectV2"]["items"]["nodes"]
                .as_array()
                .unwrap()
        })
        .collect();
    let from_graphql: Vec<Value> = nodes
        .iter()
        .map(|node| {
            let value = |field: &str, key: &str| {
                field_value(node, field).map_or(Value::Null, |value| value[key].clone())
            };
            let content = &node["content"];
            let issue = content["__typename"] == "Issue";
            json!({
                "repo": if issue { content["repository"]["nameWithOwner"].clone() } else { Value::Null },
                "n": if content["number"].is_null() { Value::Null } else { content["number"].clone() },
                "title": content["title"],
                "status": value("Status", "name"),
                "priority": value("Priority", "name"),
                // GraphQL's Float is `2.0` where `gh` prints `2`: compare the numbers.
                "estimate": value("Estimate", "number").as_f64(),
                "iteration": value("Iteration", "title"),
            })
        })
        .collect();
    let from_gh: Vec<Value> = listing["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let issue = entry["content"]["type"] == "Issue";
            json!({
                "repo": if issue { entry["content"]["repository"].clone() } else { Value::Null },
                "n": entry["content"].get("number").cloned().unwrap_or(Value::Null),
                "title": entry["title"],
                "status": entry.get("status").cloned().unwrap_or(Value::Null),
                "priority": entry.get("priority").cloned().unwrap_or(Value::Null),
                "estimate": entry.get("estimate").and_then(Value::as_f64),
                "iteration": entry["iteration"].get("title").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();

    assert_eq!(from_graphql, from_gh);
    assert_eq!(listing["totalCount"], nodes.len());
}

const READ_RATING_FACTS: &str =
    "query ReadRatingFacts($owner: String!, $name: String!, $number: Int!) { rateLimit { cost } }";

fn rating_facts(fake: &FakeGithub, number: u32) -> Value {
    let variables = json!({ "owner": "acme", "name": "demo", "number": number });
    graphql(fake, "ReadRatingFacts", READ_RATING_FACTS, &variables).json()
}

fn read_issue(fake: &FakeGithub, number: u32) -> Value {
    let alias = format!("i{number}");
    let variables = json!({ "owner": "acme", "name": "demo", alias.clone(): number });
    graphql(
        fake,
        "ReadIssues",
        "query ReadIssues { rateLimit { cost } }",
        &variables,
    )
    .json()["data"]["repository"][alias]
        .clone()
}

#[test]
fn read_rating_facts_answers_the_issue_or_not_found() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("rating-facts-acme-demo.graphql.json")
        .unwrap();

    let found = rating_facts(&fake, 101);
    let hidden = rating_facts(&fake, 24);

    let issue = &found["data"]["repository"]["issue"];
    assert_eq!(issue["title"], "Invoices");
    assert_eq!(issue["parent"]["number"], 100);
    let authors: Vec<&Value> = issue["comments"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|comment| &comment["author"])
        .collect();
    assert!(authors.contains(&&json!({ "__typename": "Bot", "login": "github-actions" })));
    let projects: Vec<&Value> = issue["projectItems"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| &item["project"]["id"])
        .collect();
    assert_eq!(projects, [&json!("PVT_kwDOAcme9"), &json!("PVT_kwDOAcme7")]);
    // `projectItems @include(if: $withProject)`: false leaves the field out.
    let no_project = graphql(
        &fake,
        "ReadRatingFacts",
        READ_RATING_FACTS,
        &json!({ "owner": "acme", "name": "demo", "number": 101, "withProject": false }),
    )
    .json();
    let bare = &no_project["data"]["repository"]["issue"];
    assert_eq!(bare["title"], "Invoices");
    assert!(bare.get("projectItems").is_none(), "{bare}");
    assert_eq!(hidden["data"]["repository"]["issue"], Value::Null);
    assert_eq!(hidden["errors"][0]["type"], "NOT_FOUND");
}

#[test]
fn an_issue_edit_changes_every_served_copy_and_moves_updated_at() {
    let fake = FakeGithub::start().unwrap();
    for name in [
        "rating-facts-acme-demo.graphql.json",
        "issues-acme-demo.graphql.json",
        "epic-acme-demo-100.graphql.json",
    ] {
        fake.serve_fixture(name).unwrap();
    }
    let before = read_issue(&fake, 101);

    fake.edit_issue(
        "acme/demo#101",
        IssueEdit {
            title: Some("Quarterly invoices".to_owned()),
            body: Some("One invoice a quarter.".to_owned()),
            state: Some(IssueState::Closed),
            comment: Some(IssueComment {
                author: "reviewer-a".to_owned(),
                body: "Quarterly is fine.".to_owned(),
                bot: false,
            }),
        },
    )
    .unwrap();
    let first = read_issue(&fake, 101);
    fake.edit_issue("acme/demo#101", IssueEdit::default())
        .unwrap();
    let second = read_issue(&fake, 101);

    let facts = rating_facts(&fake, 101);
    let issue = &facts["data"]["repository"]["issue"];
    assert_eq!(issue["title"], "Quarterly invoices");
    assert_eq!(issue["body"], "One invoice a quarter.");
    assert_eq!(issue["state"], "CLOSED");
    assert_eq!(
        issue["comments"]["nodes"].as_array().unwrap().last(),
        Some(
            &json!({ "author": { "__typename": "User", "login": "reviewer-a" }, "body": "Quarterly is fine." })
        )
    );
    assert_eq!(first["title"], "Quarterly invoices");
    assert_eq!(first["state"], "CLOSED");
    assert_ne!(first["updatedAt"], before["updatedAt"]);
    assert_ne!(
        second["updatedAt"], first["updatedAt"],
        "every edit moves it"
    );
    // The epic's sub-issue node has no `url`; it is the issue by number and repository.
    let epic = graphql(
        &fake,
        "EpicTree",
        "query EpicTree { rateLimit { cost } }",
        &json!({ "owner": "acme", "name": "demo", "number": 100 }),
    )
    .json();
    assert_eq!(
        epic["data"]["repository"]["issue"]["subIssues"]["nodes"][0]["title"],
        "Quarterly invoices"
    );
    // Another issue keeps its own facts.
    assert_eq!(read_issue(&fake, 17)["title"], "Store audit entries");
}

#[test]
fn an_edit_of_an_issue_no_fixture_serves_is_refused() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("rating-facts-acme-demo.graphql.json")
        .unwrap();

    let unknown = fake.edit_issue("acme/demo#999", IssueEdit::default());
    let malformed = fake.edit_issue("acme-demo-101", IssueEdit::default());

    assert!(unknown.is_err(), "{unknown:?}");
    assert!(malformed.is_err(), "{malformed:?}");
}

#[test]
fn the_scenario_endpoint_takes_an_issue_edit() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("rating-facts-acme-demo.graphql.json")
        .unwrap();
    let control = |body: &Value| {
        send(
            fake.url(),
            "POST",
            "/_fake/scenario",
            &[("Content-Type", "application/json")],
            &body.to_string(),
        )
    };

    let edited = control(&json!({
        "control": "editIssue",
        "key": "acme/demo#101",
        "edit": { "body": "One invoice a quarter.", "comment": { "author": "dependabot", "body": "Bumped.", "bot": true } },
    }));
    let unknown = control(&json!({ "control": "editIssue", "key": "acme/demo#999", "edit": {} }));

    assert_eq!(edited.status, 204);
    assert_eq!(unknown.status, 400);
    let issue = &rating_facts(&fake, 101)["data"]["repository"]["issue"];
    assert_eq!(issue["body"], "One invoice a quarter.");
    assert_eq!(issue["title"], "Invoices");
    assert_eq!(
        issue["comments"]["nodes"].as_array().unwrap().last(),
        Some(
            &json!({ "author": { "__typename": "Bot", "login": "dependabot" }, "body": "Bumped." })
        )
    );
}

#[test]
fn the_binary_prints_its_url_first() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_fake-github"))
        .arg("--fixtures")
        .arg(testkit::github::fixtures_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut first = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut first)
        .unwrap();
    let url = first
        .trim_end()
        .strip_prefix("listening ")
        .unwrap()
        .to_owned();

    let scenario = send(
        &url,
        "POST",
        "/_fake/scenario",
        &[("Content-Type", "application/json")],
        &json!({ "control": "nextSecondaryLimit", "retryAfter": 3 }).to_string(),
    );
    let limited = send(&url, "GET", "/repos/acme/api/issues", &[], "");
    let served = send(&url, "GET", "/repos/acme/api/issues", &[], "");
    child.kill().unwrap();
    child.wait().unwrap();

    assert!(url.starts_with("http://127.0.0.1:"), "{first:?}");
    assert_eq!(scenario.status, 204);
    assert_eq!(limited.status, 403);
    assert_eq!(limited.header("retry-after"), Some("3"));
    assert_eq!(served.status, 200);
}

/// Plan A T14: a `gh` listing (`*.gh.json`) is no envelope by design, so serving the fixtures
/// folder skips it without a line; only another JSON that is no envelope is reported.
#[test]
fn serving_the_fixtures_folder_skips_the_gh_listing_without_a_line() {
    let fake = FakeGithub::start().unwrap();

    let skipped = fake.serve_dir(&testkit::github::fixtures_dir()).unwrap();

    assert_eq!(skipped, Vec::<std::path::PathBuf>::new());
}

#[test]
fn the_binary_says_nothing_on_stderr_for_the_fixtures_folder() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_fake-github"))
        .arg("--fixtures")
        .arg(testkit::github::fixtures_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut first)
        .unwrap();
    child.kill().unwrap();
    let output = child.wait_with_output().unwrap();

    assert!(first.starts_with("listening "), "{first:?}");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
}

#[test]
fn dropping_the_fake_ends_its_open_connections() {
    let fake = FakeGithub::start().unwrap();
    let address = fake.url().strip_prefix("http://").unwrap().to_owned();
    let mut idle = TcpStream::connect(&address).unwrap();
    // A keep-alive request answered, the connection left open as a client pool keeps it.
    idle.write_all(format!("GET /rate_limit HTTP/1.1\r\nHost: {address}\r\n\r\n").as_bytes())
        .unwrap();
    let mut first = [0_u8; 12];
    idle.read_exact(&mut first).unwrap();

    drop(fake);

    let mut rest = Vec::new();
    // Windows may report the close as a reset rather than EOF: that read returning is the point.
    let _ = idle.read_to_end(&mut rest);
    // read_to_end returned: the fake closed the connection the client kept open.
    assert_eq!(&first, b"HTTP/1.1 200");
}

#[test]
fn set_reset_moves_the_reset_header() {
    let fake = FakeGithub::start().unwrap();
    let before = get(&fake, "/rate_limit", &[]);

    fake.set_reset(Resource::Core, 1_793_538_000).unwrap();
    let rest = get(&fake, "/rate_limit", &[]);
    let control = send(
        fake.url(),
        "POST",
        "/_fake/scenario",
        &[("Content-Type", "application/json")],
        &json!({ "control": "setReset", "resource": "graphql", "at": 1_793_539_000 }).to_string(),
    );
    let query = graphql(
        &fake,
        "RateLimit",
        "query RateLimit { rateLimit { cost remaining resetAt } }",
        &json!({}),
    );

    assert_ne!(before.header("x-ratelimit-reset"), Some("1793538000"));
    assert_eq!(rest.header("x-ratelimit-reset"), Some("1793538000"));
    assert_eq!(rest.json()["resources"]["core"]["reset"], 1_793_538_000);
    assert_eq!(control.status, 204);
    assert_eq!(query.header("x-ratelimit-reset"), Some("1793539000"));
    assert_eq!(
        query.json()["data"]["rateLimit"]["resetAt"],
        "2026-11-01T13:16:40Z"
    );
}

#[test]
fn set_status_moves_a_card() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();

    fake.set_status("acme/demo#15", "On Hold").unwrap();
    let control = send(
        fake.url(),
        "POST",
        "/_fake/scenario",
        &[("Content-Type", "application/json")],
        &json!({ "control": "setStatus", "key": "acme/demo#16", "status": "Done" }).to_string(),
    );
    let unknown_card = fake.set_status("acme/demo#999", "Done");
    let unknown_status = fake.set_status("acme/demo#15", "Shipped");
    let page = graphql(&fake, "ProjectItems", PROJECT_ITEMS, &first_page()).json();

    let status = |id: &str| field_value(item(&page, id), "Status").cloned().unwrap();
    assert_eq!(status("PVTI_acme7_15")["name"], "On Hold");
    assert_eq!(status("PVTI_acme7_15")["optionId"], "5bd1e0c2");
    assert_eq!(control.status, 204);
    assert_eq!(status("PVTI_acme7_16")["name"], "Done");
    assert_eq!(
        unknown_card,
        Err(ScenarioError::NoCard("acme/demo#999".to_owned()))
    );
    assert_eq!(
        unknown_status,
        Err(ScenarioError::NoStatus("Shipped".to_owned()))
    );
    assert_eq!(status("PVTI_acme7_17")["name"], "Todo", "the others stay");
    assert_eq!(fake.mutations().len(), 0, "a control is not a mutation");
}

#[test]
fn set_status_without_a_served_board_is_refused() {
    let fake = FakeGithub::start().unwrap();

    let refused = fake.set_status("acme/demo#15", "Done");

    assert_eq!(refused, Err(ScenarioError::NoBoard));
}

/// Two boards served, the other one first: the card's own board's Status option is set.
#[test]
fn set_status_takes_the_status_of_the_board_holding_the_card() {
    let fake = FakeGithub::start().unwrap();
    let other =
        std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("set-status-globex-3.graphql.json");
    let board = json!({ "graphql": "ProjectItems", "responses": [{
        "variables": { "owner": "globex", "number": 3 },
        "body": { "data": { "repositoryOwner": { "projectV2": {
            "id": "PVT_globex3", "title": "Globex",
            "field": { "__typename": "ProjectV2SingleSelectField", "id": "PVTSSF_globex3_status", "name": "Status",
                "options": [{ "id": "globex_done", "name": "Done" }] },
            "items": { "totalCount": 0, "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": [] },
        } } } },
    }] });
    std::fs::write(&other, board.to_string()).unwrap();
    fake.serve_file(&other).unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();

    fake.set_status("acme/demo#15", "Done").unwrap();
    let page = graphql(&fake, "ProjectItems", PROJECT_ITEMS, &first_page()).json();

    let status = field_value(item(&page, "PVTI_acme7_15"), "Status").unwrap();
    assert_eq!(status["optionId"], "98236657", "acme's Done, not globex's");
    assert_eq!(status["field"]["id"], "PVTSSF_acme7_status");
}

/// A request body over the fake's cap, sent whole: the fake reads it to its end before it
/// answers, so the close is no reset that drops the answer; a write that fails is still not the
/// test's failure, the answer is.
fn send_too_large(fake: &FakeGithub) -> Reply {
    let address = fake.url().strip_prefix("http://").unwrap();
    let mut stream = TcpStream::connect(address).unwrap();
    let length = 17 * 1024 * 1024;
    let head = format!(
        "POST /graphql HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {length}\r\n\r\n"
    );
    stream.write_all(head.as_bytes()).unwrap();
    let chunk = vec![b' '; 64 * 1024];
    for _ in 0..length / chunk.len() {
        if stream.write_all(&chunk).is_err() {
            break;
        }
    }
    // A reset after the answer (macOS, Windows) can cut the read short: keep what came.
    let mut raw = Vec::new();
    let read = stream.read_to_end(&mut raw);
    let raw = String::from_utf8_lossy(&raw);
    assert!(
        raw.contains("\r\n\r\n"),
        "the fake's answer to a body over its cap did not reach the client whole \
         ({} bytes read, {read:?}): {raw:?}",
        raw.len()
    );
    reply_of(&raw)
}

#[test]
fn a_413_carries_the_rate_headers() {
    let fake = FakeGithub::start().unwrap();
    fake.set_remaining(Resource::Graphql, 1234);

    let refused = send_too_large(&fake);

    assert_eq!(refused.status, 413);
    assert_eq!(refused.remaining(), 1234);
    assert_eq!(refused.header("x-ratelimit-resource"), Some("graphql"));
    assert!(refused.header("x-ratelimit-reset").is_some());
    assert_eq!(refused.header("x-ratelimit-limit"), Some("5000"));
}

#[test]
fn a_refused_mutation_is_not_recorded() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();

    let refused = graphql(
        &fake,
        "MoveStatus",
        "mutation MoveStatus { __typename }",
        &json!({ "projectId": "PVT_kwDOAcme7", "itemId": "PVTI_nope", "fieldId": "PVTSSF_acme7_status", "optionId": "5bd1e0c2" }),
    );

    assert_eq!(refused.json()["errors"][0]["type"], "NOT_FOUND");
    assert_eq!(fake.mutations(), Vec::<Value>::new());
}

/// Ruling B-T10c: the probe's queries are answered from the board's and the issues'
/// fixtures (the fake ignores the selection), so a card a control or a mutation moved, and
/// an edited issue, show in the probe as in the read.
#[test]
fn the_probe_queries_are_answered_from_the_board_and_issue_fixtures() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();
    fake.serve_fixture("issues-acme-demo.graphql.json").unwrap();
    fake.set_status("acme/demo#15", "On Hold").unwrap();
    fake.edit_issue(
        "acme/demo#12",
        IssueEdit {
            state: Some(IssueState::Closed),
            ..IssueEdit::default()
        },
    )
    .unwrap();

    let page = graphql(&fake, "ProbeProject", PROJECT_ITEMS, &first_page()).json();
    let issues = graphql(
        &fake,
        "ProbeIssues",
        "query ProbeIssues { rateLimit { cost remaining resetAt } }",
        &json!({ "owner": "acme", "name": "demo", "i12": 12 }),
    )
    .json();

    let status = field_value(item(&page, "PVTI_acme7_15"), "Status").unwrap();
    assert_eq!(status["name"], "On Hold");
    assert_eq!(item(&page, "PVTI_acme7_12")["content"]["state"], "CLOSED");
    assert_eq!(issues["data"]["repository"]["i12"]["state"], "CLOSED");
    assert!(issues["data"]["rateLimit"]["cost"].is_number());
}

/// A secondary limit armed for one GraphQL operation answers that operation's next request
/// only: the others go through before it.
#[test]
fn a_secondary_limit_on_one_operation_answers_only_that_operation() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();
    fake.next_secondary_limit_on("MoveStatus", Some(3));
    let variables = json!({ "projectId": "PVT_kwDOAcme7", "itemId": "PVTI_acme7_15",
        "fieldId": "PVTSSF_acme7_status", "optionId": "5bd1e0c2" });
    let mutation = "mutation MoveStatus { __typename }";

    let read = graphql(&fake, "ProjectItems", PROJECT_ITEMS, &first_page());
    let limited = graphql(&fake, "MoveStatus", mutation, &variables);
    let moved = graphql(&fake, "MoveStatus", mutation, &variables);

    assert_eq!(read.status, 200);
    assert_eq!(limited.status, 403);
    assert_eq!(limited.header("retry-after"), Some("3"));
    assert_eq!(moved.status, 200);
    assert_eq!(fake.mutations().len(), 1, "the limited one is not applied");
}

/// A status armed for one GraphQL operation answers that operation's next request only.
#[test]
fn a_status_on_one_operation_answers_only_that_operation() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();
    fake.serve_fixture("issues-acme-demo.graphql.json").unwrap();
    fake.next_status_on("ReadIssues", 422, r#"{"message": "Validation Failed"}"#);
    let issues = json!({ "owner": "acme", "name": "demo", "i17": 17 });
    let query = "query ReadIssues { rateLimit { cost remaining resetAt } }";

    let read = graphql(&fake, "ProjectItems", PROJECT_ITEMS, &first_page());
    let refused = graphql(&fake, "ReadIssues", query, &issues);
    let again = graphql(&fake, "ReadIssues", query, &issues);

    assert_eq!(read.status, 200);
    assert_eq!(refused.status, 422);
    assert_eq!(refused.json()["message"], "Validation Failed");
    assert_eq!(again.status, 200);
}

// --- Plan 2C Task 3: the agents board and the issue writes -----------------------------------

/// A fake serving `fixtures/github-agents/` whole.
fn agents_fake() -> FakeGithub {
    let fake = FakeGithub::start().unwrap();
    let skipped = fake
        .serve_dir(&testkit::github::agents_fixtures_dir())
        .unwrap();
    assert_eq!(skipped, Vec::<std::path::PathBuf>::new());
    fake
}

#[test]
fn the_agents_folder_is_served_whole_and_leaves_the_shared_one() {
    let agents = agents_fake();
    let shared = FakeGithub::start().unwrap();
    shared.serve_dir(&testkit::github::fixtures_dir()).unwrap();
    let query = "query ReadIssues($owner: String!, $name: String!) { __typename }";
    let variables = json!({ "owner": "acme", "name": "api" });

    let ours = graphql(&agents, "ReadIssues", query, &variables).json();
    let theirs = graphql(&shared, "ReadIssues", query, &variables).json();

    assert_eq!(ours["data"]["repository"]["i8"]["state"], "OPEN");
    assert_eq!(
        theirs["data"]["repository"]["i8"],
        Value::Null,
        "the shared board has no #8"
    );
}

#[test]
fn an_issue_id_is_stable_and_an_unknown_one_is_not_found() {
    let fake = agents_fake();
    let query = "query IssueIds { __typename }";
    let variables = json!({ "owner": "acme", "name": "demo", "i5": 5, "i404": 404 });

    let first = graphql(&fake, "IssueIds", query, &variables).json();
    let again = graphql(&fake, "IssueIds", query, &variables).json();

    assert_eq!(first["data"]["repository"]["i5"]["id"], "I_acme_demo_5");
    assert_eq!(first["data"]["repository"], again["data"]["repository"]);
    assert_eq!(first["data"]["repository"]["i404"], Value::Null);
    assert_eq!(first["errors"][0]["type"], "NOT_FOUND");
    assert!(first["data"]["rateLimit"]["remaining"].is_u64());
}

#[test]
fn a_write_to_an_unknown_id_is_not_found_and_not_recorded() {
    let fake = agents_fake();

    let comment = graphql(
        &fake,
        "AddComment",
        "mutation AddComment { __typename }",
        &json!({ "subjectId": "I_acme_demo_404", "body": "Handed off." }),
    )
    .json();
    let opened = graphql(
        &fake,
        "CreateIssue",
        "mutation CreateIssue { __typename }",
        &json!({ "repositoryId": "R_acme_other", "title": "A blocker", "body": "" }),
    )
    .json();

    assert_eq!(comment["errors"][0]["type"], "NOT_FOUND");
    assert_eq!(comment["data"]["addComment"], Value::Null);
    assert_eq!(opened["errors"][0]["type"], "NOT_FOUND");
    assert_eq!(fake.mutations(), Vec::<Value>::new());
}

#[test]
fn a_link_is_added_once_and_shows_in_the_probe() {
    let fake = agents_fake();
    let link = json!({ "issueId": "I_acme_demo_6", "blockingIssueId": "I_acme_demo_5" });

    for _ in 0..2 {
        graphql(
            &fake,
            "LinkBlocker",
            "mutation LinkBlocker { __typename }",
            &link,
        );
    }
    let probed = graphql(
        &fake,
        "ProbeIssues",
        "query ProbeIssues { __typename }",
        &json!({ "owner": "acme", "name": "demo", "i6": 6 }),
    )
    .json();

    let blockers = probed["data"]["repository"]["i6"]["blockedBy"]["nodes"]
        .as_array()
        .unwrap();
    assert_eq!(blockers.len(), 1, "{blockers:?}");
    assert_eq!(blockers[0]["number"], 5);
    assert_eq!(fake.mutations().len(), 2, "each applied link is recorded");
}

const ADD_ASSIGNEES: &str =
    "mutation AddAssignees($assignableId: ID!, $assigneeIds: [ID!]!) { __typename }";

/// The shared board: issue 12 of `acme/demo` has no assignee, the others have `acme-demo`.
fn shared_fake() -> FakeGithub {
    let fake = FakeGithub::start().unwrap();
    let skipped = fake.serve_dir(&testkit::github::fixtures_dir()).unwrap();
    assert_eq!(skipped, Vec::<std::path::PathBuf>::new());
    fake
}

/// An `AddAssignees` call: the viewer's id is `U_acme-demo`.
fn assign(fake: &FakeGithub, issue_id: &str) -> Value {
    let variables = json!({ "assignableId": issue_id, "assigneeIds": ["U_acme-demo"] });
    graphql(fake, "AddAssignees", ADD_ASSIGNEES, &variables).json()
}

fn assignees_of(fake: &FakeGithub, number: u32) -> Value {
    read_issue(fake, number)["assignees"]["nodes"].clone()
}

#[test]
fn an_assign_adds_the_login_once() {
    let fake = shared_fake();
    assert_eq!(assignees_of(&fake, 12), json!([]));

    let first = assign(&fake, "I_acme_demo_12");
    let again = assign(&fake, "I_acme_demo_12");

    assert_eq!(first["errors"], Value::Null, "{first}");
    assert_eq!(
        first["data"]["addAssigneesToAssignable"]["assignable"]["id"],
        "I_acme_demo_12"
    );
    assert_eq!(
        again["data"], first["data"],
        "an assignee already there is no error"
    );
    assert_eq!(assignees_of(&fake, 12), json!([{ "login": "acme-demo" }]));
    let mutations = fake.mutations();
    assert_eq!(mutations.len(), 2, "each applied assign is recorded");
    assert_eq!(mutations[0]["operationName"], "AddAssignees");
}

#[test]
fn an_assign_shows_in_the_next_issue_read() {
    let fake = shared_fake();
    let before = read_issue(&fake, 12);

    assign(&fake, "I_acme_demo_12");

    let after = read_issue(&fake, 12);
    assert_eq!(before["assignees"]["nodes"], json!([]));
    assert_eq!(
        after["assignees"]["nodes"],
        json!([{ "login": "acme-demo" }])
    );
    assert!(
        after["updatedAt"].as_str() > before["updatedAt"].as_str(),
        "an assign moves updatedAt, as any change does"
    );
    assert_eq!(
        assignees_of(&fake, 13),
        json!([{ "login": "acme-demo" }]),
        "another issue is untouched"
    );
}

#[test]
fn an_assign_to_an_unknown_id_is_not_found_and_not_recorded() {
    let fake = shared_fake();

    let unknown_issue = assign(&fake, "I_acme_demo_404");
    let unknown_user = graphql(
        &fake,
        "AddAssignees",
        ADD_ASSIGNEES,
        &json!({ "assignableId": "I_acme_demo_12", "assigneeIds": ["nobody"] }),
    )
    .json();

    assert_eq!(unknown_issue["errors"][0]["type"], "NOT_FOUND");
    assert_eq!(unknown_user["errors"][0]["type"], "NOT_FOUND");
    assert_eq!(fake.mutations(), Vec::<Value>::new());
    assert_eq!(assignees_of(&fake, 12), json!([]));
}

#[test]
fn the_viewer_id_is_served() {
    let fake = shared_fake();

    let reply = graphql(
        &fake,
        "ViewerId",
        "query ViewerId { viewer { id login } }",
        &json!({}),
    )
    .json();

    assert_eq!(
        reply["data"]["viewer"],
        json!({ "id": "U_acme-demo", "login": "acme-demo" })
    );
    assert!(reply["data"]["rateLimit"]["remaining"].is_u64());
    assert_eq!(
        fake.mutations(),
        Vec::<Value>::new(),
        "a read is not recorded"
    );
}

// Plan 3A Task 4: the fake's PRs (`fixtures/github-prs/`).

fn prs_fake() -> FakeGithub {
    let fake = FakeGithub::start().unwrap();
    let skipped = fake
        .serve_dir(&testkit::github::prs_fixtures_dir())
        .unwrap();
    assert_eq!(skipped, Vec::<std::path::PathBuf>::new());
    fake
}

fn pull(fake: &FakeGithub, number: u32) -> Value {
    let query = "query PrFacts { rateLimit { cost remaining resetAt } }";
    let variables = json!({ "owner": "acme", "name": "demo", "number": number });
    graphql(fake, "PrFacts", query, &variables).json()["data"]["repository"]["pullRequest"].clone()
}

fn control(fake: &FakeGithub, body: &Value) -> Reply {
    send(
        fake.url(),
        "POST",
        "/_fake/scenario",
        &[("Content-Type", "application/json")],
        &body.to_string(),
    )
}

#[test]
fn the_prs_folder_serves_its_board_and_each_pr() {
    let fake = prs_fake();

    let page = graphql(&fake, "ProjectItems", PROJECT_ITEMS, &first_page()).json();
    let card = item(&page, "PVTI_acme7_demo_21");

    assert_eq!(field_value(card, "Status").unwrap()["name"], "In Review");
    assert_eq!(pull(&fake, 31)["headRefName"], "gh-21");
    assert_eq!(pull(&fake, 32)["headRefName"], "reviewer-a/login-redirect");
    assert_eq!(pull(&fake, 34)["state"], "MERGED");
    assert_eq!(pull(&fake, 36)["isDraft"], true);
    assert_eq!(
        pull(&fake, 37)["closingIssuesReferences"]["nodes"][0]["number"],
        27
    );
}

#[test]
fn a_pushed_head_moves_the_head_the_commit_and_updated_at() {
    let fake = prs_fake();
    let before = pull(&fake, 31);

    let pushed = control(
        &fake,
        &json!({ "control": "pushHead", "repo": "acme/demo", "number": 31, "oid": "ab".repeat(20) }),
    );

    assert_eq!(pushed.status, 204);
    let after = pull(&fake, 31);
    assert_eq!(after["headRefOid"], "ab".repeat(20));
    assert!(after["updatedAt"].as_str() > before["updatedAt"].as_str());
    assert!(
        after["commits"]["nodes"][0]["commit"]["committedDate"].as_str()
            > before["commits"]["nodes"][0]["commit"]["committedDate"].as_str()
    );
    assert_eq!(
        after["latestReviews"]["nodes"][1]["commit"]["oid"],
        "31".repeat(20),
        "the approval stays on the older head"
    );
    assert_eq!(after["reviewDecision"], "REVIEW_REQUIRED");
}

#[test]
fn a_thread_added_then_replied_moves_its_last_comment() {
    let fake = prs_fake();

    let id = fake.add_thread("acme/demo", 31, "reviewer-a").unwrap();
    fake.reply_thread("acme/demo", 31, &id, "acme-demo")
        .unwrap();

    let threads = pull(&fake, 31)["reviewThreads"]["nodes"].clone();
    let thread = threads
        .as_array()
        .unwrap()
        .iter()
        .find(|thread| thread["id"] == id.as_str())
        .unwrap();
    assert_eq!(thread["isResolved"], false);
    assert_eq!(
        thread["comments"]["nodes"][0]["author"]["login"],
        "reviewer-a"
    );
    assert_eq!(
        thread["comments"]["nodes"][0]["author"]["__typename"],
        "User"
    );
    assert_eq!(
        thread["lastComment"]["nodes"][0]["author"]["login"],
        "acme-demo"
    );
    assert!(thread["lastComment"]["nodes"][0]["createdAt"].is_string());
    assert_eq!(
        fake.reply_thread("acme/demo", 31, "PRRT_nowhere", "acme-demo"),
        Err(ScenarioError::NoThread("PRRT_nowhere".to_owned()))
    );
}

/// Issue #137: the facts read asks `comments { url }` of a thread's first comment, so the fake
/// serves it, and a reply keeps the opener's link.
#[test]
fn an_added_thread_serves_its_first_comments_url() {
    let fake = prs_fake();

    let id = fake.add_thread("acme/demo", 31, "reviewer-a").unwrap();
    fake.reply_thread("acme/demo", 31, &id, "acme-demo")
        .unwrap();

    let threads = pull(&fake, 31)["reviewThreads"]["nodes"].clone();
    let thread = threads
        .as_array()
        .unwrap()
        .iter()
        .find(|thread| thread["id"] == id.as_str())
        .unwrap();
    let url = thread["comments"]["nodes"][0]["url"].as_str().unwrap();
    assert!(
        url.starts_with("https://github.com/acme/demo/pull/31#discussion_r"),
        "{url}"
    );
}

#[test]
fn checks_and_mergeable_are_set_and_the_probe_sees_them() {
    let fake = prs_fake();
    let rollup = json!({ "state": "FAILURE", "contexts": { "pageInfo": { "hasNextPage": false }, "nodes": [
        { "__typename": "CheckRun", "name": "build", "status": "COMPLETED", "conclusion": "FAILURE" },
    ] } });

    fake.set_checks("acme/demo", 31, rollup).unwrap();
    fake.set_mergeable("acme/demo", 31, "CONFLICTING").unwrap();

    let node = pull(&fake, 31);
    assert_eq!(node["mergeable"], "CONFLICTING");
    assert_eq!(node["mergeStateStatus"], "DIRTY");
    let probe = graphql(
        &fake,
        "ProbePulls",
        "query ProbePulls { rateLimit { cost remaining resetAt } }",
        &json!({ "owner": "acme", "name": "demo", "p31": 31, "p99": 99 }),
    )
    .json();
    let line = &probe["data"]["repository"]["p31"];
    assert_eq!(
        line["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"],
        "FAILURE"
    );
    assert_eq!(probe["data"]["repository"]["p99"], Value::Null);
    assert_eq!(probe["errors"][0]["type"], "NOT_FOUND");
    assert_eq!(
        fake.set_mergeable("acme/demo", 31, "MAYBE"),
        Err(ScenarioError::BadValue("MAYBE".to_owned()))
    );
    assert_eq!(
        fake.set_checks("acme/demo", 99, Value::Null),
        Err(ScenarioError::NoPull("acme/demo#99".to_owned()))
    );
}

#[test]
fn a_repository_with_no_required_reviews_has_a_null_decision() {
    let dir = tempfile::tempdir().unwrap();
    let mut pulls: Value = serde_json::from_str(
        &std::fs::read_to_string(
            testkit::github::prs_fixtures_dir().join("pulls-acme-demo.graphql.json"),
        )
        .unwrap(),
    )
    .unwrap();
    pulls["noRequiredReviews"] = json!(true);
    let path = dir.path().join("pulls-acme-demo.graphql.json");
    std::fs::write(&path, pulls.to_string()).unwrap();
    let fake = FakeGithub::start().unwrap();
    fake.serve_file(&path).unwrap();

    assert_eq!(pull(&fake, 31)["reviewDecision"], Value::Null);
}

#[test]
fn a_review_replaces_the_reviewers_latest_and_leaves_the_request() {
    let fake = prs_fake();

    fake.add_review("acme/demo", 37, "reviewer-a", "APPROVED")
        .unwrap();

    let node = pull(&fake, 37);
    let reviews = node["latestReviews"]["nodes"].as_array().unwrap();
    assert_eq!(reviews.len(), 1);
    assert_eq!(reviews[0]["author"]["id"], "U_reviewer_a");
    assert_eq!(reviews[0]["commit"]["oid"], node["headRefOid"]);
    assert_eq!(
        node["reviewRequests"]["nodes"],
        json!([]),
        "a review answers its request"
    );
    assert_eq!(node["reviewDecision"], "APPROVED");
    assert_eq!(
        fake.add_review("acme/demo", 37, "reviewer-a", "LIKED"),
        Err(ScenarioError::BadValue("LIKED".to_owned()))
    );
}

#[test]
fn the_merge_is_refused_on_another_head_and_recorded_on_its_own() {
    let fake = prs_fake();
    let merge = "mutation MergePullRequest { __typename }";
    let variables = |head: &str| json!({ "pullRequestId": "PR_acme_demo_37", "expectedHeadOid": head, "mergeMethod": "SQUASH" });

    // #37 sits at BLOCKED in the fixture: GitHub refuses a merge a rule blocks.
    let blocked = graphql(
        &fake,
        "MergePullRequest",
        merge,
        &variables(&"37".repeat(20)),
    )
    .json();
    assert_eq!(blocked["data"]["mergePullRequest"], Value::Null);
    assert_eq!(blocked["errors"][0]["type"], "UNPROCESSABLE");
    fake.set_mergeable("acme/demo", 37, "MERGEABLE").unwrap();

    let refused = graphql(
        &fake,
        "MergePullRequest",
        merge,
        &variables(&"ab".repeat(20)),
    )
    .json();
    let merged = graphql(
        &fake,
        "MergePullRequest",
        merge,
        &variables(&"37".repeat(20)),
    )
    .json();
    let again = graphql(
        &fake,
        "MergePullRequest",
        merge,
        &variables(&"37".repeat(20)),
    )
    .json();

    assert_eq!(refused["data"]["mergePullRequest"], Value::Null);
    assert_eq!(
        refused["errors"][0],
        json!({ "type": "UNPROCESSABLE", "path": ["mergePullRequest"], "message": "Head branch was modified. Review and try the merge again." })
    );
    assert_eq!(
        merged["data"]["mergePullRequest"]["pullRequest"]["state"],
        "MERGED"
    );
    assert_eq!(
        again["data"]["mergePullRequest"],
        Value::Null,
        "merged already"
    );
    assert_eq!(fake.mutations().len(), 1);
    let issue = graphql(
        &fake,
        "ReadIssues",
        "query ReadIssues { __typename }",
        &json!({ "owner": "acme", "name": "demo", "i27": 27 }),
    )
    .json();
    assert_eq!(issue["data"]["repository"]["i27"]["state"], "CLOSED");
}

#[test]
fn a_closed_pr_leaves_the_open_only_closing_references_and_a_merged_one_stays() {
    let fake = prs_fake();
    let nodes = |fake: &FakeGithub, issue: u32| {
        rating_facts(fake, issue)["data"]["repository"]["issue"]["closedByPullRequestsReferences"]
            ["nodes"]
            .clone()
    };
    assert_eq!(nodes(&fake, 21).as_array().unwrap().len(), 1);
    assert_eq!(nodes(&fake, 22).as_array().unwrap().len(), 1);

    fake.close_pr("acme/demo", 31).unwrap();
    fake.set_mergeable("acme/demo", 32, "MERGEABLE").unwrap();
    let merge = "mutation MergePullRequest { __typename }";
    let variables = json!({ "pullRequestId": "PR_acme_demo_32", "mergeMethod": "SQUASH" });
    graphql(&fake, "MergePullRequest", merge, &variables).json();

    assert_eq!(nodes(&fake, 21), json!([]), "closed, not merged: dropped");
    let kept = nodes(&fake, 22);
    assert_eq!(kept[0]["state"], "MERGED", "merged: kept");
}

#[test]
fn a_draft_pr_is_not_merged() {
    let fake = prs_fake();
    fake.set_mergeable("acme/demo", 36, "MERGEABLE").unwrap();
    let merge = "mutation MergePullRequest { __typename }";
    let variables = json!({ "pullRequestId": "PR_acme_demo_36", "mergeMethod": "SQUASH" });
    let reply = graphql(&fake, "MergePullRequest", merge, &variables).json();

    assert_eq!(reply["data"]["mergePullRequest"], Value::Null);
    assert_eq!(reply["errors"][0]["type"], "UNPROCESSABLE");
    assert_eq!(pull(&fake, 36)["state"], "OPEN");
}

#[test]
fn a_contents_file_fixture_is_served_at_its_ref_only() {
    let fake = prs_fake();
    let path = "/repos/acme/demo/contents/docs/shots/settings.png";

    let other = get(&fake, &format!("{path}?ref={}", "35".repeat(20)), &[]);
    assert_eq!(other.status, 404, "another ref is not served");

    // The PNG is not UTF-8, so `send` cannot read it: the bytes are read raw here.
    let address = fake.url().strip_prefix("http://").unwrap();
    let mut stream = TcpStream::connect(address).unwrap();
    let request = format!(
        "GET {path}?ref={} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n",
        "31".repeat(20)
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let png = std::fs::read(testkit::github::prs_fixtures_dir().join("settings.png")).unwrap();
    assert!(raw.ends_with(&png), "the file's own bytes");
    let head = String::from_utf8_lossy(&raw[..raw.len() - png.len()]).to_ascii_lowercase();
    assert!(head.starts_with("http/1.1 200"), "{head}");
    assert!(
        head.contains("content-type: application/vnd.github.raw+json"),
        "{head}"
    );
}

#[test]
fn a_later_comment_review_keeps_the_approval() {
    let fake = prs_fake();
    fake.add_review("acme/demo", 37, "reviewer-a", "APPROVED")
        .unwrap();
    fake.add_review("acme/demo", 37, "reviewer-a", "COMMENTED")
        .unwrap();

    assert_eq!(pull(&fake, 37)["reviewDecision"], "APPROVED");
}

// User-flow P1 Task 10: the engine opens the PR (`RepositoryId`, `PullRequestOfHead`,
// `CreatePullRequest`; `UserId` for the reviewers' node ids).

const ANY_QUERY: &str = "query Any { __typename }";

fn create_pr(fake: &FakeGithub, head: &str, body: &str) -> Value {
    let variables = json!({
        "repositoryId": "R_acme_demo",
        "baseRefName": "main",
        "headRefName": head,
        "title": "Sort the list",
        "body": body,
        "draft": false,
    });
    graphql(fake, "CreatePullRequest", ANY_QUERY, &variables).json()
}

fn pr_of_head(fake: &FakeGithub, head: &str) -> Value {
    let variables = json!({ "owner": "acme", "name": "demo", "head": head });
    graphql(fake, "PullRequestOfHead", ANY_QUERY, &variables).json()["data"]["repository"]
        ["pullRequests"]["nodes"]
        .clone()
}

#[test]
fn the_repository_id_names_the_default_branch() {
    let fake = shared_fake();

    let answer = graphql(
        &fake,
        "RepositoryId",
        ANY_QUERY,
        &json!({ "owner": "acme", "name": "demo" }),
    )
    .json();
    let unknown = graphql(
        &fake,
        "RepositoryId",
        ANY_QUERY,
        &json!({ "owner": "acme", "name": "nowhere" }),
    )
    .json();

    assert_eq!(answer["data"]["repository"]["id"], "R_acme_demo");
    assert_eq!(
        answer["data"]["repository"]["defaultBranchRef"]["name"],
        "main"
    );
    assert_eq!(unknown["data"]["repository"], Value::Null);
    assert_eq!(unknown["errors"][0]["type"], "NOT_FOUND");
}

#[test]
fn a_created_pr_is_open_for_its_head_and_a_second_is_unprocessable() {
    let fake = prs_fake();

    let created = create_pr(&fake, "gh-17-sort", "Sorts it.\n\nCloses #17");
    let again = create_pr(&fake, "gh-17-sort", "Sorts it.");

    let pr = &created["data"]["createPullRequest"]["pullRequest"];
    let number = u32::try_from(pr["number"].as_u64().unwrap()).unwrap();
    assert!(number > 37, "after every number the fake serves: {number}");
    assert_eq!(
        pr["url"],
        format!("https://github.com/acme/demo/pull/{number}")
    );
    assert_eq!(pr["isDraft"], false);
    assert_eq!(again["data"]["createPullRequest"], Value::Null);
    assert_eq!(
        again["errors"][0],
        json!({ "type": "UNPROCESSABLE", "path": ["createPullRequest"], "message": "A pull request already exists for acme:gh-17-sort." })
    );
    assert_eq!(fake.mutations().len(), 1, "the refused one is not recorded");
    let read = pull(&fake, number);
    assert_eq!(read["headRefName"], "gh-17-sort");
    assert_eq!(read["baseRefName"], "main");
    assert_eq!(read["state"], "OPEN");
    assert_eq!(read["reviewDecision"], "REVIEW_REQUIRED");
    assert_eq!(read["closingIssuesReferences"]["nodes"][0]["number"], 17);
    assert_eq!(pr_of_head(&fake, "gh-17-sort")[0]["number"], number);
}

#[test]
fn a_head_with_no_open_pr_has_none() {
    let fake = shared_fake();

    assert_eq!(pr_of_head(&fake, "gh-17-sort"), json!([]));

    let created = create_pr(&fake, "gh-17-sort", "Sorts it.");
    let number = &created["data"]["createPullRequest"]["pullRequest"]["number"];
    assert_eq!(pr_of_head(&fake, "gh-17-sort")[0]["number"], *number);
    assert_eq!(pr_of_head(&fake, "gh-21"), json!([]));
}

#[test]
fn reviewers_asked_by_login_show_on_a_created_pr() {
    let fake = prs_fake();
    let created = create_pr(&fake, "gh-17-sort", "Sorts it.");
    let pr = created["data"]["createPullRequest"]["pullRequest"].clone();
    let variables = json!({ "pullRequestId": pr["id"], "userLogins": ["reviewer-b"],
        "botLogins": ["copilot-pull-request-reviewer"], "union": true });

    let asked = graphql(&fake, "RequestReviewsByLogin", ANY_QUERY, &variables).json();
    let again = graphql(&fake, "RequestReviewsByLogin", ANY_QUERY, &variables).json();

    assert_eq!(
        asked["data"]["requestReviewsByLogin"]["pullRequest"]["id"],
        pr["id"]
    );
    assert_eq!(
        again["data"]["requestReviewsByLogin"]["pullRequest"]["id"],
        pr["id"]
    );
    let number = u32::try_from(pr["number"].as_u64().unwrap()).unwrap();
    let requests = pull(&fake, number)["reviewRequests"]["nodes"].clone();
    let asked: Vec<(&str, &str)> = requests
        .as_array()
        .unwrap()
        .iter()
        .map(|request| {
            (
                request["requestedReviewer"]["login"].as_str().unwrap(),
                request["requestedReviewer"]["__typename"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        asked,
        [
            ("reviewer-b", "User"),
            ("copilot-pull-request-reviewer", "Bot")
        ],
        "each once"
    );
    assert_eq!(fake.mutations().len(), 3);
}

#[test]
fn a_forks_pr_of_the_same_branch_name_is_listed_with_its_repository() {
    let fake = prs_fake();
    create_pr(&fake, "gh-17-sort", "Sorts it.");

    let nodes = pr_of_head(&fake, "gh-17-sort");

    assert_eq!(nodes[0]["headRepository"]["nameWithOwner"], "acme/demo");
}

// User-flow P2 Task 9: the remote branch (`RefOf`, `DeleteRef`; the controls `setBranch` and
// `setDeleteBranchOnMerge`).

fn ref_of(fake: &FakeGithub, branch: &str) -> Value {
    let variables = json!({
        "owner": "acme",
        "name": "demo",
        "qualifiedName": format!("refs/heads/{branch}"),
        "branch": branch,
    });
    graphql(fake, "RefOf", ANY_QUERY, &variables).json()["data"]["repository"].clone()
}

fn delete_ref(fake: &FakeGithub, id: &str) -> Value {
    graphql(fake, "DeleteRef", ANY_QUERY, &json!({ "refId": id })).json()
}

#[test]
fn a_branch_reads_its_head_and_the_repositorys_delete_on_merge() {
    let fake = prs_fake();
    let oid = "5".repeat(40);
    fake.set_branch("acme/demo", "gh-17-sort", &oid, "2026-11-10T09:00:00Z")
        .unwrap();

    let read = ref_of(&fake, "gh-17-sort");
    let none = ref_of(&fake, "gh-99-none");
    fake.set_delete_branch_on_merge("acme/demo", true).unwrap();
    let deletes = ref_of(&fake, "gh-17-sort");

    assert_eq!(read["deleteBranchOnMerge"], false);
    assert_eq!(read["defaultBranchRef"]["name"], "main");
    assert_eq!(read["pullRequests"]["nodes"], json!([]));
    assert_eq!(read["ref"]["id"], "REF_acme_demo_gh-17-sort");
    assert_eq!(read["ref"]["target"]["oid"], oid.as_str());
    assert_eq!(
        read["ref"]["target"]["committedDate"],
        "2026-11-10T09:00:00Z"
    );
    assert_eq!(none["ref"], Value::Null);
    assert_eq!(deletes["deleteBranchOnMerge"], true);
    assert!(fake.mutations().is_empty(), "a control is no mutation");
    let unknown = control(
        &fake,
        &json!({"control": "setDeleteBranchOnMerge", "repo": "acme/nowhere", "on": true}),
    );
    assert_eq!(unknown.status, 400, "{}", unknown.body);
}

#[test]
fn a_prs_head_is_a_branch_until_it_is_deleted() {
    let fake = prs_fake();
    let created = create_pr(&fake, "gh-17-sort", "Sorts it.");
    let head = created["data"]["createPullRequest"]["pullRequest"]["headRefOid"].clone();

    let read = ref_of(&fake, "gh-17-sort");
    let unknown = delete_ref(&fake, "REF_acme_demo_gh-99-none");
    let deleted = delete_ref(&fake, "REF_acme_demo_gh-17-sort");
    let after = ref_of(&fake, "gh-17-sort");

    assert_eq!(read["ref"]["target"]["oid"], head);
    assert_eq!(unknown["errors"][0]["type"], "NOT_FOUND");
    assert_eq!(
        deleted["data"]["deleteRef"],
        json!({ "clientMutationId": null })
    );
    assert_eq!(after["ref"], Value::Null);
    let operations: Vec<Value> = fake
        .mutations()
        .iter()
        .map(|mutation| mutation["operationName"].clone())
        .collect();
    assert_eq!(
        operations,
        [json!("CreatePullRequest"), json!("DeleteRef")],
        "the refused delete is not recorded"
    );
}

/// Ruling R39: the open PRs based on a branch, which its delete would close.
#[test]
fn a_branch_reads_the_open_prs_based_on_it() {
    let fake = prs_fake();
    let variables = json!({
        "repositoryId": "R_acme_demo",
        "baseRefName": "gh-17-sort",
        "headRefName": "gh-18-filter",
        "title": "Filter the list",
        "body": "On top of the sort.",
        "draft": false,
    });
    let created = graphql(&fake, "CreatePullRequest", ANY_QUERY, &variables).json();
    let number = created["data"]["createPullRequest"]["pullRequest"]["number"].clone();

    let based = ref_of(&fake, "gh-17-sort");

    assert_eq!(
        based["pullRequests"]["nodes"],
        json!([{ "number": number }])
    );
}

/// One `ReadRatingFacts` answer of issue 30 of `acme/demo` whose linked PRs are `prs`.
fn linked_facts(prs: &Value) -> Value {
    json!({ "graphql": "ReadRatingFacts", "responses": [{
        "variables": { "owner": "acme", "name": "demo", "number": 30 },
        "body": { "data": { "repository": { "issue": {
            "number": 30, "url": "https://github.com/acme/demo/issues/30",
            "title": "Sort the list", "body": "", "issueType": null, "state": "OPEN",
            "comments": { "nodes": [] }, "parent": null, "blockedBy": { "nodes": [] },
            "closedByPullRequestsReferences": { "nodes": prs },
        } } } },
    }] })
}

/// The rating read's repository facts (Ruling R44): the default branch `main`, and each linked
/// PR's head repository: the issue's own unless the fixture names one (a fork, or `null` for a
/// fork that is gone).
#[test]
fn the_rating_facts_name_the_default_branch_and_each_linked_prs_head_repository() {
    let pr = |number: u32| {
        json!({ "url": format!("https://github.com/acme/demo/pull/{number}"), "state": "OPEN",
            "isDraft": true, "headRefName": "main", "number": number, "title": "", "body": "",
            "files": { "nodes": [] } })
    };
    let (mut fork, mut gone) = (pr(41), pr(42));
    fork["headRepository"] = json!({ "nameWithOwner": "contributor/demo" });
    gone["headRepository"] = Value::Null;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rating-facts-linked.graphql.json");
    std::fs::write(
        &path,
        linked_facts(&json!([pr(40), fork, gone])).to_string(),
    )
    .unwrap();
    let fake = FakeGithub::start().unwrap();
    fake.serve_file(&path).unwrap();

    let repository = rating_facts(&fake, 30)["data"]["repository"].clone();

    assert_eq!(repository["defaultBranchRef"], json!({ "name": "main" }));
    let heads: Vec<&Value> = repository["issue"]["closedByPullRequestsReferences"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pr| &pr["headRepository"])
        .collect();
    assert_eq!(
        heads,
        [
            &json!({ "nameWithOwner": "acme/demo" }),
            &json!({ "nameWithOwner": "contributor/demo" }),
            &Value::Null,
        ]
    );
    // An issue the token cannot see keeps `repository.issue: null`.
    fake.serve_fixture("rating-facts-acme-demo.graphql.json")
        .unwrap();
    assert_eq!(
        rating_facts(&fake, 24)["data"]["repository"]["issue"],
        Value::Null
    );
}

fn pick(fake: &FakeGithub, query: &str, first: u32) -> Value {
    let variables = json!({ "query": query, "first": first });
    graphql(
        fake,
        "PickIssues",
        "query PickIssues { rateLimit { cost } }",
        &variables,
    )
    .json()["data"]["search"]
        .clone()
}

fn numbers(search: &Value) -> Vec<u64> {
    search["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["number"].as_u64().unwrap())
        .collect()
}

/// User-flow P3 Task 8: `CreateIssue` opens an issue the next `PickIssues` search finds, and
/// the search filters the served issues as GitHub's does.
#[test]
fn the_fake_github_creates_and_searches_issues() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("issues-acme-demo.graphql.json").unwrap();
    let open = pick(&fake, "repo:acme/demo is:issue is:open", 50);
    let before = open["issueCount"].as_u64().unwrap();
    assert!(before > 0, "{open}");
    assert!(
        numbers(&open).windows(2).all(|pair| pair[0] > pair[1]),
        "newest first: {open}"
    );
    assert_eq!(open["nodes"][0]["repository"]["nameWithOwner"], "acme/demo");

    let created = graphql(
        &fake,
        "CreateIssue",
        "mutation CreateIssue { createIssue { issue { id } } }",
        &json!({ "repositoryId": "R_acme_demo", "title": "Export the report as CSV", "body": "Users want a CSV." }),
    )
    .json();
    let number = created["data"]["createIssue"]["issue"]["number"]
        .as_u64()
        .unwrap();
    let found = pick(&fake, "repo:acme/demo is:issue is:open report csv", 50);
    assert_eq!(numbers(&found), [number], "{found}");
    assert_eq!(found["nodes"][0]["title"], "Export the report as CSV");
    let all = pick(&fake, "repo:acme/demo is:issue is:open", 1);
    assert_eq!(all["issueCount"].as_u64(), Some(before + 1));
    assert_eq!(numbers(&all), [number], "at most `first`");

    // Filters: the viewer's own, a label no served issue has, another repository.
    let mine = pick(&fake, "repo:acme/demo is:issue is:open assignee:@me", 50);
    assert!(
        !numbers(&mine).is_empty(),
        "the viewer has open issues: {mine}"
    );
    assert!(
        mine["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|node| node["assignees"]["nodes"][0]["login"] == "acme-demo"),
        "{mine}"
    );
    let labelled = pick(
        &fake,
        "repo:acme/demo is:issue is:open label:\"good first\"",
        50,
    );
    assert_eq!(labelled["issueCount"], 0);
    let elsewhere = pick(&fake, "repo:acme/web is:issue is:open", 50);
    assert_eq!(elsewhere["issueCount"], 0);
}

#[test]
fn a_pr_merged_on_github_is_merged_with_no_mutation_and_closes_its_issue() {
    let fake = prs_fake();

    fake.merge_pr("acme/demo", 32).unwrap();

    let merged = pull(&fake, 32);
    assert_eq!(merged["state"], "MERGED");
    assert!(merged["mergedAt"].is_string(), "{merged}");
    assert_eq!(
        fake.mutations().len(),
        0,
        "a merge on GitHub is no write of the app's"
    );
    let kept = rating_facts(&fake, 22)["data"]["repository"]["issue"]
        ["closedByPullRequestsReferences"]["nodes"]
        .clone();
    assert_eq!(kept[0]["state"], "MERGED");
    let issue = graphql(
        &fake,
        "ReadIssues",
        "query ReadIssues { __typename }",
        &json!({ "owner": "acme", "name": "demo", "i22": 22 }),
    )
    .json();
    assert_eq!(issue["data"]["repository"]["i22"]["state"], "CLOSED");
    // The control as a scenario's JSON names it too.
    assert!(fake.merge_pr("acme/demo", 999).is_err());
}

/// The engine's issue #37: a split part's writes. A new issue assigned to the viewer, linked as
/// a sub-issue of #15 (its served copies list it, and it names #15 its parent), added to the
/// board, and given #15's card's iteration, which the card's read gives by id.
#[test]
fn a_split_parts_writes_open_link_card_and_iterate_the_sub_issue() {
    let fake = FakeGithub::start().unwrap();
    for fixture in [
        "project-acme-7-items.graphql.json",
        "issues-acme-demo.graphql.json",
        "rating-facts-acme-demo.graphql.json",
    ] {
        fake.serve_fixture(fixture).unwrap();
    }
    let mutate = |operation: &str, variables: &Value| {
        graphql(
            &fake,
            operation,
            &format!("mutation {operation} {{ x }}"),
            variables,
        )
        .json()
    };

    let opened = mutate(
        "CreateIssue",
        &json!({ "repositoryId": "R_acme_demo", "title": "Read-only key", "body": "Part of #15",
            "assigneeIds": ["U_acme-demo"] }),
    );
    let child = opened["data"]["createIssue"]["issue"].clone();
    let number = u32::try_from(child["number"].as_u64().unwrap()).unwrap();
    assert_eq!(
        read_issue(&fake, number)["assignees"]["nodes"][0]["login"],
        "acme-demo"
    );

    let linked = mutate(
        "AddSubIssue",
        &json!({ "issueId": "I_acme_demo_15", "subIssueId": child["id"] }),
    );
    assert_eq!(
        linked["data"]["addSubIssue"]["issue"]["id"],
        "I_acme_demo_15"
    );
    let parent = read_issue(&fake, 15);
    assert_eq!(parent["subIssues"]["nodes"][0]["number"], number);
    assert_eq!(parent["subIssuesSummary"]["total"], 1);
    assert_eq!(read_issue(&fake, number)["parent"]["number"], 15);

    let carded = mutate(
        "AddProjectItem",
        &json!({ "projectId": "PVT_kwDOAcme7", "contentId": child["id"] }),
    );
    let card = carded["data"]["addProjectV2ItemById"]["item"]["id"].clone();
    let iteration = graphql(
        &fake,
        "CardIteration",
        "query CardIteration { x }",
        &json!({ "card": "PVTI_acme7_15" }),
    )
    .json();
    let value = iteration["data"]["node"]["fieldValues"]["nodes"][0].clone();
    assert_eq!(value["iterationId"], "3c1f9a7e");
    let set = mutate(
        "SetIteration",
        &json!({ "projectId": "PVT_kwDOAcme7", "itemId": card,
            "fieldId": value["field"]["id"], "iterationId": "3c1f9a7e" }),
    );
    assert_eq!(
        set["data"]["updateProjectV2ItemFieldValue"]["projectV2Item"]["id"],
        card
    );
    let page = graphql(&fake, "ProjectItems", PROJECT_ITEMS, &first_page()).json();
    let added = item(&page, card.as_str().unwrap());
    assert_eq!(added["content"]["number"], number);
    assert_eq!(
        field_value(added, "Iteration").unwrap()["title"],
        "Iteration 4"
    );
    let names: Vec<Value> = fake
        .mutations()
        .iter()
        .map(|mutation| mutation["operationName"].clone())
        .collect();
    assert_eq!(
        names,
        [
            "CreateIssue",
            "AddSubIssue",
            "AddProjectItem",
            "SetIteration"
        ]
    );
}

// Review desk Task 10: `AddPullRequestReview` on the review fixtures, where acme/api#482 is a
// teammate's PR at head `4a…4a` whose diff adds 12 lines to `src/export.rs`.

const ADD_REVIEW: &str = "mutation AddPullRequestReview($pullRequestId: ID!, $commitOID: GitObjectID, $event: PullRequestReviewEvent!, $body: String, $threads: [DraftPullRequestReviewThread]) { addPullRequestReview(input: {}) { pullRequestReview { state submittedAt commit { oid } } } }";
const REVIEW_HEAD: &str = "4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a";

fn reviews_fake() -> FakeGithub {
    let fake = FakeGithub::start().unwrap();
    fake.serve_dir(&reviews_fixtures_dir()).unwrap();
    fake
}

fn add_review(fake: &FakeGithub, variables: &Value) -> Reply {
    graphql(fake, "AddPullRequestReview", ADD_REVIEW, variables)
}

fn review_of(reply: &Reply) -> Value {
    reply.json()["data"]["addPullRequestReview"]["pullRequestReview"].clone()
}

fn first_error(reply: &Reply) -> (Value, Value) {
    let errors = &reply.json()["errors"][0];
    (errors["type"].clone(), errors["message"].clone())
}

#[test]
fn a_review_event_is_put_as_its_state_and_recorded() {
    for (event, state) in [
        ("APPROVE", "APPROVED"),
        ("REQUEST_CHANGES", "CHANGES_REQUESTED"),
        ("COMMENT", "COMMENTED"),
    ] {
        let fake = reviews_fake();

        let reply = add_review(
            &fake,
            &json!({ "pullRequestId": "PR_acme_api_482", "commitOID": REVIEW_HEAD,
                "event": event, "body": "Looks right." }),
        );

        let review = review_of(&reply);
        assert_eq!(review["state"], state, "{event}");
        assert_eq!(review["commit"]["oid"], REVIEW_HEAD);
        assert!(review["submittedAt"].is_string());
        assert_eq!(fake.mutations().len(), 1, "{event}");
    }
}

#[test]
fn a_review_of_no_pr_is_not_found_and_not_recorded() {
    let fake = reviews_fake();

    let reply = add_review(
        &fake,
        &json!({ "pullRequestId": "PR_nowhere", "event": "COMMENT", "body": "" }),
    );

    assert_eq!(first_error(&reply).0, "NOT_FOUND");
    assert_eq!(fake.mutations(), Vec::<Value>::new());
}

#[test]
fn a_thread_outside_the_diff_refuses_the_whole_review() {
    let fake = reviews_fake();

    let reply = add_review(
        &fake,
        &json!({ "pullRequestId": "PR_acme_api_482", "commitOID": REVIEW_HEAD,
            "event": "COMMENT", "body": "",
            "threads": [{"path": "src/export.rs", "line": 13, "side": "RIGHT", "body": "x"}] }),
    );

    assert_eq!(
        first_error(&reply),
        (json!("UNPROCESSABLE"), json!("Line could not be resolved"))
    );
    assert_eq!(fake.mutations(), Vec::<Value>::new());
}

#[test]
fn a_review_with_no_commit_is_put_at_the_head() {
    let fake = reviews_fake();

    let reply = add_review(
        &fake,
        &json!({ "pullRequestId": "PR_acme_api_482", "event": "COMMENT", "body": "" }),
    );

    assert_eq!(review_of(&reply)["commit"]["oid"], REVIEW_HEAD);
}

#[test]
fn a_lost_answer_is_applied_once_and_answers_502() {
    let fake = reviews_fake();
    fake.lose_next_answer_on("AddPullRequestReview");
    let variables = json!({ "pullRequestId": "PR_acme_api_482", "commitOID": REVIEW_HEAD,
        "event": "COMMENT", "body": "" });

    let lost = add_review(&fake, &variables);
    let next = add_review(&fake, &variables);

    assert_eq!(lost.status, 502);
    assert_eq!(next.status, 200, "lost once");
    assert_eq!(review_of(&next)["state"], "COMMENTED");
    assert_eq!(fake.mutations().len(), 2, "the lost one was applied");
}

#[test]
fn a_commit_that_is_not_the_prs_is_refused() {
    let fake = reviews_fake();

    let reply = add_review(
        &fake,
        &json!({ "pullRequestId": "PR_acme_api_482", "commitOID": "9".repeat(40),
            "event": "COMMENT", "body": "" }),
    );

    assert_eq!(first_error(&reply).0, "UNPROCESSABLE");
    assert_eq!(fake.mutations(), Vec::<Value>::new());
}

#[test]
fn an_earlier_head_of_the_pr_takes_a_review() {
    let fake = reviews_fake();
    fake.push_head("acme/api", 482, &"5b".repeat(20)).unwrap();

    let reply = add_review(
        &fake,
        &json!({ "pullRequestId": "PR_acme_api_482", "commitOID": REVIEW_HEAD,
            "event": "COMMENT", "body": "" }),
    );

    assert_eq!(review_of(&reply)["commit"]["oid"], REVIEW_HEAD);
}

#[test]
fn an_approval_of_the_viewers_own_pr_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let source = reviews_fixtures_dir().join("pulls-acme-api.graphql.json");
    let mine = std::fs::read_to_string(&source)
        .unwrap()
        .replace("\"login\": \"teammate-a\"", "\"login\": \"acme-demo\"");
    let path = dir.path().join("pulls-acme-api.graphql.json");
    std::fs::write(&path, mine).unwrap();
    let fake = FakeGithub::start().unwrap();
    fake.serve_file(&path).unwrap();

    let refused = add_review(
        &fake,
        &json!({ "pullRequestId": "PR_acme_api_482", "commitOID": REVIEW_HEAD,
            "event": "APPROVE", "body": "" }),
    );
    let commented = add_review(
        &fake,
        &json!({ "pullRequestId": "PR_acme_api_482", "commitOID": REVIEW_HEAD,
            "event": "COMMENT", "body": "" }),
    );

    assert_eq!(
        first_error(&refused),
        (
            json!("UNPROCESSABLE"),
            json!("Review Can not approve your own pull request")
        )
    );
    assert_eq!(review_of(&commented)["state"], "COMMENTED");
    assert_eq!(fake.mutations().len(), 1);
}
