//! The On Hold move on a real GitHub project, by hand: the real half of what
//! `move_status_moves_the_fakes_card` (`github_board.rs`) proves on the fake. It moves one
//! card's Status to B and back to A through the engine's own `move_status`, as
//! `gh project item-edit` does, and reads each move back through the engine's project read.
//!
//! Everything comes from the environment; nothing here names a project:
//! - `JARVIS_TEST_PROJECT`: `<owner>/<number>` of the project;
//! - `JARVIS_TEST_ITEM`: the project item's node id (`PVTI_...`), whose Status is A now;
//! - `JARVIS_TEST_STATUS_A`, `JARVIS_TEST_STATUS_B`: two Status option names, by default
//!   `Todo` and `On Hold`.
//!
//! The token is `gh auth token`'s, with the `project` scope (`gh auth refresh -s project`).
//! It is never printed. Without the two required variables the test says so and passes.
//!
//! Claim 11 of the phase 2 spec (Plan 2C) is here too, on the test repository:
//! - `JARVIS_TEST_REPO`: `<owner>/<name>`;
//! - `JARVIS_TEST_ISSUE`, `JARVIS_TEST_BLOCKER`: two open issue numbers in it.
//!
//! It prints the Mutation type's link fields and `createIssue`, comments, links and opens one
//! issue through `GithubClient::mutate`, reads them back, then undoes each write and reads
//! again. Without the three variables it says so and passes.

use std::env;
use std::sync::Arc;

use jarvis_engine::domain::{CallKind, Resource, Source};
use jarvis_engine::github::{
    BoardIds, GITHUB_API, GithubClient, GithubError, GithubOptions, GraphqlData, MoveOutcome,
    Mutation, ScopeRead, Token, TokenFuture, TokenSource, Url, move_status, read_scope,
};
use jarvis_engine::store::SystemClock;
use serde_json::{Value, json};

/// The token `gh auth token` gave, read once.
struct GhToken(Token);

impl TokenSource for GhToken {
    fn token(&self) -> TokenFuture<'_> {
        let token = self.0.clone();
        Box::pin(async move { Ok::<_, GithubError>(token) })
    }
}

/// `gh auth token`, as argv. Its stdout goes into a [`Token`] untouched by any format, so no
/// message can show it; a failure names the exit status only.
async fn gh_token() -> Token {
    let output = tokio::process::Command::new("gh")
        .args(["auth", "token"])
        .output()
        .await;
    let Ok(output) = output else {
        panic!("gh did not start: is it on PATH?");
    };
    assert!(
        output.status.success(),
        "gh auth token failed ({}): run gh auth login",
        output.status
    );
    let token = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    assert!(!token.is_empty(), "gh auth token printed no token");
    Token::new(token)
}

fn named(variable: &str, default: &str) -> String {
    env::var(variable)
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

/// The Status of the item `item_id` in a project read; none when it is not among the read's
/// first 500 items or has no Status.
fn status_of(read: &ScopeRead, item_id: &str) -> Option<String> {
    read.items
        .iter()
        .find(|item| item.item_id.as_deref() == Some(item_id))?
        .fields
        .status
        .clone()
}

fn option_of<'a>(board: &'a BoardIds, name: &str) -> &'a str {
    let Some(id) = board.options.get(name) else {
        panic!(
            "the project's Status has no option {name:?}; it has {:?}",
            board.options.keys().collect::<Vec<_>>()
        );
    };
    id
}

#[tokio::test]
#[ignore = "needs a real GitHub test project; run by hand"]
async fn move_status_moves_a_real_card_and_back() {
    let (Ok(project), Ok(item_id)) = (
        env::var("JARVIS_TEST_PROJECT"),
        env::var("JARVIS_TEST_ITEM"),
    ) else {
        eprintln!(
            "skipped: set JARVIS_TEST_PROJECT=<owner>/<number> and JARVIS_TEST_ITEM=<item node id> \
             (optional JARVIS_TEST_STATUS_A, JARVIS_TEST_STATUS_B) to move a real card"
        );
        return;
    };
    let status_a = named("JARVIS_TEST_STATUS_A", "Todo");
    let status_b = named("JARVIS_TEST_STATUS_B", "On Hold");
    assert_ne!(status_a, status_b, "Status A and B must differ");

    let client = GithubClient::new(
        Url::parse(GITHUB_API).unwrap(),
        Arc::new(GhToken(gh_token().await)),
        Arc::new(SystemClock),
        GithubOptions::default(),
    );
    let scope = Source::Iteration {
        project,
        query: None,
        view: None,
    };
    let before = read_scope(&client, &scope).await.unwrap();
    let budget = client.budget(Resource::Graphql);
    assert!(
        budget.as_ref().is_some_and(|budget| budget.limit > 0),
        "GitHub's GraphQL budget was not read: {budget:?}"
    );
    let board = before.board.as_ref().unwrap();
    // The card must start on A: it then ends where it started, and a refusal moves nothing.
    assert_eq!(
        status_of(&before, &item_id).as_deref(),
        Some(status_a.as_str()),
        "the item must be among the project's first 500 items, on {status_a:?}, before the test \
         moves it"
    );
    let (option_a, option_b) = (option_of(board, &status_a), option_of(board, &status_b));
    let (project_id, field_id) = (&board.project_id, &board.status_field_id);

    let to_b = move_status(&client, project_id, &item_id, field_id, option_b).await;
    assert_eq!(to_b, Ok(MoveOutcome::Moved), "the move to B");
    // Read B, then move back before any assertion on it: once B is set, nothing fails before
    // the move back is sent.
    let status_now = || async {
        read_scope(&client, &scope)
            .await
            .map(|read| status_of(&read, &item_id))
    };
    let on_b = status_now().await;
    let to_a = move_status(&client, project_id, &item_id, field_id, option_a).await;
    let on_a = status_now().await;

    assert_eq!(
        on_b,
        Ok(Some(status_b.clone())),
        "the read after the move to B"
    );
    assert_eq!(to_a, Ok(MoveOutcome::Moved), "the move back to A");
    assert_eq!(
        on_a,
        Ok(Some(status_a.clone())),
        "the read after the move back"
    );
    // The line that tells a real run from a skip: both print `ok`.
    let budget = client.budget(Resource::Graphql);
    eprintln!(
        "moved {item_id}: {status_a} -> {status_b} -> {status_a}; GraphQL budget {:?}",
        budget.map(|budget| (budget.remaining, budget.limit))
    );
}

// ---------------------------------------------------------------------------------------
// Claim 11: the GitHub writes Plan 2C sends

/// One fact for the spec: `[claim 11] <label>: <value>`.
fn fact(label: &str, value: impl std::fmt::Display) {
    println!("[claim 11] {label}: {value}");
}

const MUTATIONS: &str = "query Claim11Mutations {
  __type(name: \"Mutation\") {
    fields { name args { name type { name kind ofType { name kind } } } }
  }
  rateLimit { cost remaining resetAt }
}";

const TYPE_FIELDS: &str = "query Claim11Type($name: String!) {
  __type(name: $name) {
    name
    inputFields { name type { name kind ofType { name kind } } }
    fields { name type { name kind ofType { name kind } } }
  }
  rateLimit { cost remaining resetAt }
}";

const REPOSITORY: &str =
    "query Claim11Repo($owner: String!, $name: String!, $issue: Int!, $blocker: Int!) {
  repository(owner: $owner, name: $name) {
    id hasIssuesEnabled viewerPermission
    issue(number: $issue) { id number }
    blocker: issue(number: $blocker) { id number }
  }
  rateLimit { cost remaining resetAt }
}";

const BLOCKED_BY: &str = "query Claim11BlockedBy($owner: String!, $name: String!, $issue: Int!) {
  repository(owner: $owner, name: $name) {
    issue(number: $issue) { blockedBy(first: 20) { nodes { number } } }
  }
  rateLimit { cost remaining resetAt }
}";

const NODES: &str = "query Claim11Nodes($ids: [ID!]!) {
  nodes(ids: $ids) {
    __typename
    ... on IssueComment { id url }
    ... on Issue { id number state title }
  }
  rateLimit { cost remaining resetAt }
}";

const ADD_COMMENT: &str = "mutation Claim11Comment($input: AddCommentInput!) {
  addComment(input: $input) { commentEdge { node { id url } } }
}";

const CREATE_ISSUE: &str = "mutation Claim11CreateIssue($input: CreateIssueInput!) {
  createIssue(input: $input) { issue { id number url } }
}";

const DELETE_COMMENT: &str = "mutation Claim11DeleteComment($input: DeleteIssueCommentInput!) {
  deleteIssueComment(input: $input) { clientMutationId }
}";

const DELETE_ISSUE: &str = "mutation Claim11DeleteIssue($input: DeleteIssueInput!) {
  deleteIssue(input: $input) { clientMutationId }
}";

const CLOSE_ISSUE: &str = "mutation Claim11CloseIssue($input: CloseIssueInput!) {
  closeIssue(input: $input) { issue { state } }
}";

/// A read through `GithubClient::graphql`: its `data`, with its `errors` printed under `label`.
async fn read(
    client: &GithubClient,
    label: &str,
    operation: &'static str,
    query: &str,
    variables: Value,
) -> Option<Value> {
    let answer: Result<GraphqlData<Value>, GithubError> = client
        .graphql(operation, query, variables, CallKind::UserRead)
        .await;
    match answer {
        Ok(answer) => {
            if !answer.errors.is_empty() {
                fact(&format!("{label}: errors"), format!("{:?}", answer.errors));
            }
            answer.data
        }
        Err(error) => {
            fact(&format!("{label}: failed"), error);
            None
        }
    }
}

/// A write through `GithubClient::mutate`: its `data`, with its `errors` printed under
/// `label`. The client runs without the write guard, so a `Guarded` answer is a fault.
async fn write(
    client: &GithubClient,
    label: &str,
    operation: &'static str,
    query: &'static str,
    variables: Value,
) -> Option<Value> {
    match client.mutate(operation, query, variables).await {
        Ok(Mutation::Sent(answer)) => {
            fact(&format!("{label}: errors"), format!("{:?}", answer.errors));
            fact(
                &format!("{label}: data"),
                answer.data.as_ref().unwrap_or(&Value::Null),
            );
            answer.data
        }
        Ok(Mutation::Guarded) => {
            fact(label, "held by the write guard (it must be off here)");
            None
        }
        Err(error) => {
            fact(&format!("{label}: failed"), error);
            None
        }
    }
}

/// A type ref's name, through one `NON_NULL` or `LIST` wrapper.
fn type_name(ty: &Value) -> Option<&str> {
    ty["name"]
        .as_str()
        .or_else(|| ty["ofType"]["name"].as_str())
}

/// Whether `name` is a GraphQL name (`[_A-Za-z][_0-9A-Za-z]*`), so it may go into query text.
fn is_graphql_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first == '_' || first.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// One link mutation as the introspection names it: the field, its `input` type, and which
/// input field takes the blocked issue's id and which the blocker's.
#[derive(Debug, Clone)]
struct LinkMutation {
    field: String,
    input: String,
    issue_field: String,
    blocker_field: String,
}

impl LinkMutation {
    /// Built from a Mutation field and its input type's fields: the input's two `ID` fields
    /// besides `clientMutationId`, the one whose name holds "block" taking the blocker. None
    /// when the shape is any other, or a name is no GraphQL name.
    fn of(field: &Value, input_fields: &[Value]) -> Option<Self> {
        let name = field["name"].as_str()?;
        let input = field["args"]
            .as_array()?
            .iter()
            .find(|arg| arg["name"] == "input")
            .and_then(|arg| type_name(&arg["type"]))?;
        let ids: Vec<&str> = input_fields
            .iter()
            .filter(|field| type_name(&field["type"]) == Some("ID"))
            .filter_map(|field| field["name"].as_str())
            .filter(|name| *name != "clientMutationId")
            .collect();
        let [first, second] = ids.as_slice() else {
            return None;
        };
        let holds_block = |name: &str| name.to_ascii_lowercase().contains("block");
        let (blocker, issue) = match (holds_block(first), holds_block(second)) {
            (true, false) => (*first, *second),
            (false, true) => (*second, *first),
            _ => return None,
        };
        [name, input, issue, blocker]
            .iter()
            .all(|name| is_graphql_name(name))
            .then(|| Self {
                field: name.to_owned(),
                input: input.to_owned(),
                issue_field: issue.to_owned(),
                blocker_field: blocker.to_owned(),
            })
    }

    /// The mutation's text, built at run time from the introspected names, leaked to the
    /// `'static` that `GithubClient::mutate` takes (a test's one-off).
    fn query(&self) -> &'static str {
        let text = format!(
            "mutation Claim11Link($input: {}!) {{\n  {}(input: $input) {{ __typename }}\n}}",
            self.input, self.field
        );
        Box::leak(text.into_boxed_str())
    }

    fn variables(&self, issue_id: &str, blocker_id: &str) -> Value {
        let mut input = serde_json::Map::new();
        input.insert(self.issue_field.clone(), json!(issue_id));
        input.insert(self.blocker_field.clone(), json!(blocker_id));
        json!({ "input": input })
    }
}

/// A type's `inputFields` and `fields`, printed under `label`.
async fn type_fields(client: &GithubClient, label: &str, name: &str) -> (Vec<Value>, Vec<Value>) {
    let data = read(
        client,
        label,
        "Claim11Type",
        TYPE_FIELDS,
        json!({ "name": name }),
    )
    .await;
    let ty = data.as_ref().map_or(&Value::Null, |data| &data["__type"]);
    let list = |key: &str| ty[key].as_array().cloned().unwrap_or_default();
    let (inputs, fields) = (list("inputFields"), list("fields"));
    if !inputs.is_empty() {
        fact(
            &format!("{label} {name} inputFields"),
            Value::from(inputs.clone()),
        );
    }
    (inputs, fields)
}

/// The blocked-by numbers of the issue, as the `blockedBy` connection reads them.
async fn blocked_by(client: &GithubClient, label: &str, owner: &str, name: &str, issue: i64) {
    let data = read(
        client,
        label,
        "Claim11BlockedBy",
        BLOCKED_BY,
        json!({ "owner": owner, "name": name, "issue": issue }),
    )
    .await;
    let nodes = data.as_ref().map_or(&Value::Null, |data| {
        &data["repository"]["issue"]["blockedBy"]["nodes"]
    });
    fact(&format!("{label}: blockedBy"), nodes);
}

/// The comment's and the new issue's nodes (null once gone), printed under `label`.
async fn nodes(client: &GithubClient, label: &str, ids: &[&str]) -> Vec<Value> {
    if ids.is_empty() {
        return Vec::new();
    }
    let data = read(client, label, "Claim11Nodes", NODES, json!({ "ids": ids })).await;
    let nodes = data
        .as_ref()
        .and_then(|data| data["nodes"].as_array().cloned())
        .unwrap_or_default();
    fact(&format!("{label}: nodes"), Value::from(nodes.clone()));
    nodes
}

#[tokio::test]
#[ignore = "writes to a real GitHub test repository and undoes it; run by hand"]
async fn claim_11_the_github_writes_on_the_test_repository() {
    let (Ok(repo), Ok(issue), Ok(blocker)) = (
        env::var("JARVIS_TEST_REPO"),
        env::var("JARVIS_TEST_ISSUE"),
        env::var("JARVIS_TEST_BLOCKER"),
    ) else {
        eprintln!(
            "skipped: set JARVIS_TEST_REPO=<owner>/<name>, JARVIS_TEST_ISSUE=<n> and \
             JARVIS_TEST_BLOCKER=<m> (two open issues of the test repository) to run claim 11"
        );
        return;
    };
    let Some((owner, name)) = repo.split_once('/') else {
        panic!("JARVIS_TEST_REPO must be <owner>/<name>");
    };
    let issue: i64 = issue.parse().expect("JARVIS_TEST_ISSUE is a number");
    let blocker: i64 = blocker.parse().expect("JARVIS_TEST_BLOCKER is a number");
    assert_ne!(issue, blocker, "the issue and its blocker must differ");
    let client = GithubClient::new(
        Url::parse(GITHUB_API).unwrap(),
        Arc::new(GhToken(gh_token().await)),
        Arc::new(SystemClock),
        GithubOptions::default(),
    );
    let (add, remove) = link_mutations(&client).await;
    fact("the link mutation taken", format!("{add:?}"));
    fact("its remove counterpart", format!("{remove:?}"));
    let target = Target {
        owner,
        name,
        issue,
        blocker,
    };
    write_and_undo(&client, &target, add.as_ref(), remove.as_ref()).await;
}

/// The schema: prints the Mutation fields that link, `createIssue`, and the Issue fields
/// that read a link; the add link mutation and its remove counterpart, by name at run time.
async fn link_mutations(client: &GithubClient) -> (Option<LinkMutation>, Option<LinkMutation>) {
    let data = read(
        client,
        "introspection",
        "Claim11Mutations",
        MUTATIONS,
        json!({}),
    )
    .await;
    let fields = data
        .as_ref()
        .and_then(|data| data["__type"]["fields"].as_array().cloned())
        .unwrap_or_default();
    fact("Mutation fields", fields.len());
    let matches = |field: &&Value| {
        field["name"].as_str().is_some_and(|name| {
            let lower = name.to_ascii_lowercase();
            lower.contains("block") || lower.contains("depend") || name == "createIssue"
        })
    };
    let mut links = Vec::new();
    for field in fields.iter().filter(matches) {
        fact(
            &format!("Mutation.{}", field["name"].as_str().unwrap_or("?")),
            &field["args"],
        );
        let input = field["args"]
            .as_array()
            .and_then(|args| args.iter().find(|arg| arg["name"] == "input"))
            .and_then(|arg| type_name(&arg["type"]))
            .map(str::to_owned);
        let Some(input) = input else { continue };
        let (inputs, _) = type_fields(client, "input type", &input).await;
        if let Some(link) = LinkMutation::of(field, &inputs) {
            links.push(link);
        }
    }
    let (_, issue_fields) = type_fields(client, "Issue type", "Issue").await;
    for field in issue_fields.iter().filter(matches) {
        fact(
            &format!("Issue.{}", field["name"].as_str().unwrap_or("?")),
            &field["type"],
        );
    }
    // The add mutation: an `add…` field that names "block", "blockedBy" first; its remove
    // counterpart is the same name with `remove` for `add`.
    let lower = |link: &LinkMutation| link.field.to_ascii_lowercase();
    let add = links
        .iter()
        .filter(|link| lower(link).starts_with("add"))
        .min_by_key(|link| !lower(link).contains("blockedby"))
        .cloned();
    let remove = add.as_ref().and_then(|add| {
        let wanted = format!("remove{}", &add.field[3..]).to_ascii_lowercase();
        links.iter().find(|link| lower(link) == wanted).cloned()
    });
    (add, remove)
}

/// The test repository and its two issues, as claim 11 reads and writes them.
struct Target<'a> {
    owner: &'a str,
    name: &'a str,
    issue: i64,
    blocker: i64,
}

/// What the writes left to undo.
struct Written<'a> {
    issue_id: &'a str,
    blocker_id: &'a str,
    linked: bool,
    comment_id: Option<String>,
    created_id: Option<String>,
}

/// The writes, their read back, the undo and the read again; panics only before the first
/// write and after the undo.
async fn write_and_undo(
    client: &GithubClient,
    target: &Target<'_>,
    add: Option<&LinkMutation>,
    remove: Option<&LinkMutation>,
) {
    let Target {
        owner,
        name,
        issue,
        blocker,
    } = *target;
    // The repository and the two issues.
    let data = read(
        client,
        "repository read",
        "Claim11Repo",
        REPOSITORY,
        json!({ "owner": owner, "name": name, "issue": issue, "blocker": blocker }),
    )
    .await;
    let repository = data
        .as_ref()
        .map_or(&Value::Null, |data| &data["repository"]);
    fact(
        "repository [hasIssuesEnabled, viewerPermission]",
        json!([
            repository["hasIssuesEnabled"],
            repository["viewerPermission"]
        ]),
    );
    let (Some(repository_id), Some(issue_id), Some(blocker_id)) = (
        repository["id"].as_str(),
        repository["issue"]["id"].as_str(),
        repository["blocker"]["id"].as_str(),
    ) else {
        panic!("the repository or an issue did not read: {repository}");
    };
    blocked_by(client, "before", owner, name, issue).await;

    // The writes. Nothing below panics before the undo has run.
    let comment = write(
        client,
        "addComment",
        "Claim11Comment",
        ADD_COMMENT,
        json!({ "input": {
            "subjectId": issue_id,
            "body": "Claim 11: a scratch comment the test deletes at once.",
        }}),
    )
    .await;
    let comment_id = comment
        .as_ref()
        .and_then(|data| data["addComment"]["commentEdge"]["node"]["id"].as_str())
        .map(str::to_owned);
    let linked = link(client, add, issue_id, blocker_id).await;
    let created = write(
        client,
        "createIssue",
        "Claim11CreateIssue",
        CREATE_ISSUE,
        json!({ "input": {
            "repositoryId": repository_id,
            "title": "Claim 11: a scratch issue",
            "body": "Opened by a by-hand test; it deletes or closes it at once.",
        }}),
    )
    .await;
    let created_id = created
        .as_ref()
        .and_then(|data| data["createIssue"]["issue"]["id"].as_str())
        .map(str::to_owned);

    // Read back.
    blocked_by(client, "after the writes", owner, name, issue).await;
    let ids: Vec<&str> = [comment_id.as_deref(), created_id.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    nodes(client, "after the writes", &ids).await;

    let written = Written {
        issue_id,
        blocker_id,
        linked,
        comment_id: comment_id.clone(),
        created_id: created_id.clone(),
    };
    undo(client, remove, &written).await;

    // Read again, then say what is left.
    blocked_by(client, "after the undo", owner, name, issue).await;
    let left = nodes(client, "after the undo", &ids).await;
    let open: Vec<&Value> = left
        .iter()
        .filter(|node| !node.is_null() && node["state"] != "CLOSED")
        .collect();
    fact(
        "GraphQL budget",
        format!(
            "{:?}",
            client
                .budget(Resource::Graphql)
                .map(|budget| (budget.remaining, budget.limit))
        ),
    );
    assert!(
        open.is_empty(),
        "the undo left a write in place: {open:?} (delete it by hand)"
    );
}

/// Sends the introspected link mutation; whether its payload came back (the link landed).
async fn link(
    client: &GithubClient,
    add: Option<&LinkMutation>,
    issue_id: &str,
    blocker_id: &str,
) -> bool {
    let Some(add) = add else {
        fact("link", "no link mutation found: not sent");
        return false;
    };
    write(
        client,
        &add.field,
        "Claim11Link",
        add.query(),
        add.variables(issue_id, blocker_id),
    )
    .await
    .is_some_and(|data| !data[&add.field].is_null())
}

/// Undoes every write that landed:the link by its remove counterpart, the comment by
/// `deleteIssueComment`, the new issue by `deleteIssue`, else `closeIssue`.
async fn undo(client: &GithubClient, remove: Option<&LinkMutation>, written: &Written<'_>) {
    if written.linked {
        match remove {
            Some(remove) => {
                write(
                    client,
                    &remove.field,
                    "Claim11Link",
                    remove.query(),
                    remove.variables(written.issue_id, written.blocker_id),
                )
                .await;
            }
            None => fact("UNDO", "LEFT: the link, no remove counterpart found"),
        }
    }
    if let Some(id) = &written.comment_id {
        write(
            client,
            "deleteIssueComment",
            "Claim11DeleteComment",
            DELETE_COMMENT,
            json!({ "input": { "id": id } }),
        )
        .await;
    }
    if let Some(id) = &written.created_id {
        let deleted = write(
            client,
            "deleteIssue",
            "Claim11DeleteIssue",
            DELETE_ISSUE,
            json!({ "input": { "issueId": id } }),
        )
        .await
        .is_some_and(|data| !data["deleteIssue"].is_null());
        if !deleted {
            write(
                client,
                "closeIssue",
                "Claim11CloseIssue",
                CLOSE_ISSUE,
                json!({ "input": { "issueId": id } }),
            )
            .await;
        }
    }
}

// ---------------------------------------------------------------------------------------
// Plan 3A claims A to E: the pull request reads and writes, on the test repository
//
// Inputs (all from the environment; absent ones say so and pass):
// - `JARVIS_TEST_REPO`: `<owner>/<name>`;
// - `JARVIS_TEST_PR`: the number of a planted open PR with Copilot's review and its thread;
// - `JARVIS_TEST_ISSUE`: an open issue number (claim E closes it and reopens it).
//
// Every write is undone by the test that made it. Claim A never merges: it sends a wrong
// `expectedHeadOid` only, and sends nothing when the input has no such field.

/// The head a merge cannot have: forty zeros.
const WRONG_HEAD: &str = "0000000000000000000000000000000000000000";

const PR_NODE: &str = "query ClaimPr($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    id
    pullRequest(number: $number) {
      id state headRefOid mergeable mergeStateStatus updatedAt
      reviewRequests(first: 20) { nodes { requestedReviewer {
        __typename ... on User { id login } ... on Bot { id login } ... on Team { id slug } } } }
      latestReviews(first: 20) { nodes { state commit { oid }
        author { __typename login ... on User { id } ... on Bot { id } } } }
      reviewThreads(first: 20) { nodes { id isResolved
        comments(first: 1) { nodes { id author { login __typename } } } } }
      commits(last: 1) { nodes { commit { checkSuites(first: 10) { nodes { id app { slug } } } } } }
    }
  }
  rateLimit { cost remaining resetAt }
}";

const PR_STATE: &str = "query ClaimPrState($id: ID!) {
  node(id: $id) { ... on PullRequest { state updatedAt mergeable mergeStateStatus } }
  rateLimit { cost remaining resetAt }
}";

const MERGE_PR: &str = "mutation ClaimMerge($input: MergePullRequestInput!) {
  mergePullRequest(input: $input) { pullRequest { state } }
}";

const RESOLVE_THREAD: &str = "mutation ClaimResolve($input: ResolveReviewThreadInput!) {
  resolveReviewThread(input: $input) { thread { id isResolved } }
}";

const UNRESOLVE_THREAD: &str = "mutation ClaimUnresolve($input: UnresolveReviewThreadInput!) {
  unresolveReviewThread(input: $input) { thread { id isResolved } }
}";

const THREAD_STATE: &str = "query ClaimThread($id: ID!) {
  node(id: $id) { ... on PullRequestReviewThread { id isResolved } }
  rateLimit { cost remaining resetAt }
}";

const REQUEST_REVIEWS: &str = "mutation ClaimRequest($input: RequestReviewsInput!) {
  requestReviews(input: $input) { pullRequest { reviewRequests(first: 20) { nodes {
    requestedReviewer { __typename ... on User { login } ... on Bot { login } ... on Team { slug } }
  } } } }
}";

const THREAD_REPLY: &str = "mutation ClaimReply($input: AddPullRequestReviewThreadReplyInput!) {
  addPullRequestReviewThreadReply(input: $input) { comment { id } }
}";

const DELETE_REVIEW_COMMENT: &str =
    "mutation ClaimDeleteReply($input: DeletePullRequestReviewCommentInput!) {
  deletePullRequestReviewComment(input: $input) { clientMutationId }
}";

const RERUN_SUITE: &str = "mutation ClaimRerun($input: RerequestCheckSuiteInput!) {
  rerequestCheckSuite(input: $input) { clientMutationId }
}";

const ISSUE_NODE: &str = "query ClaimIssue($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) { issue(number: $number) { id state stateReason } }
  rateLimit { cost remaining resetAt }
}";

const CLOSE_ISSUE_REASON: &str = "mutation ClaimClose($input: CloseIssueInput!) {
  closeIssue(input: $input) { issue { state stateReason } }
}";

const REOPEN_ISSUE: &str = "mutation ClaimReopen($input: ReopenIssueInput!) {
  reopenIssue(input: $input) { issue { state stateReason } }
}";

/// Claim D's read. Task 4 owns the real `PrFacts` query and Task 5 the real `ProbePulls`;
/// this copies the fields the old Node read asked, so the cost measured is the port's.
const PR_FACTS_COST: &str = "query ClaimPrFacts($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      url state mergedAt isDraft createdAt mergeable mergeStateStatus reviewDecision headRefOid
      commits(last: 1) { nodes { commit { committedDate statusCheckRollup {
        contexts(first: 100) { pageInfo { hasNextPage } nodes {
          __typename
          ... on CheckRun { name status conclusion }
          ... on StatusContext { context state }
        } }
      } } } }
      latestReviews(first: 50) { nodes { state submittedAt author { login __typename } commit { oid } } }
      reviewRequests(first: 20) { nodes { requestedReviewer { __typename ... on User { login } ... on Team { slug } ... on Bot { login } } } }
      reviewThreads(first: 100) { pageInfo { hasNextPage } nodes {
        id isResolved
        comments(first: 1) { nodes { author { login __typename } } }
        lastComment: comments(last: 1) { nodes { createdAt author { login __typename } } }
      } }
      comments(last: 30) { nodes { createdAt authorAssociation author { login __typename } } }
    }
  }
  rateLimit { cost remaining resetAt }
}";

/// The probe's pull request line, `aliases` times over the same PR (the cost counts nodes,
/// not distinct PRs).
fn probe_pulls(aliases: usize) -> String {
    let line = |at: usize| {
        format!(
            "p{at}: pullRequest(number: $number) {{ number updatedAt headRefOid mergeable \
             mergeStateStatus commits(last: 1) {{ nodes {{ commit {{ statusCheckRollup {{ state }} }} }} }} }}"
        )
    };
    let lines: Vec<String> = (0..aliases).map(line).collect();
    format!(
        "query ClaimProbePulls($owner: String!, $name: String!, $number: Int!) {{\n  \
         repository(owner: $owner, name: $name) {{ {} }}\n  rateLimit {{ cost remaining resetAt }}\n}}",
        lines.join(" ")
    )
}

/// The planted PR as the claims read it.
struct Pull {
    client: GithubClient,
    owner: String,
    name: String,
    number: i64,
    repository_id: String,
    id: String,
    head: String,
    pr: Value,
}

#[expect(clippy::unwrap_used, reason = "a constant URL in a by-hand test")]
async fn client() -> GithubClient {
    GithubClient::new(
        Url::parse(GITHUB_API).unwrap(),
        Arc::new(GhToken(gh_token().await)),
        Arc::new(SystemClock),
        GithubOptions::default(),
    )
}

fn repo_of_env() -> Option<(String, String)> {
    let repo = env::var("JARVIS_TEST_REPO").ok()?;
    let (owner, name) = repo.split_once('/')?;
    Some((owner.to_owned(), name.to_owned()))
}

impl Pull {
    /// Reads the planted PR; none (with a note) when `JARVIS_TEST_REPO` or `JARVIS_TEST_PR`
    /// is absent.
    async fn of_env(claim: &str) -> Option<Self> {
        let (Some((owner, name)), Some(number)) = (
            repo_of_env(),
            env::var("JARVIS_TEST_PR")
                .ok()
                .and_then(|number| number.parse::<i64>().ok()),
        ) else {
            eprintln!(
                "skipped: set JARVIS_TEST_REPO=<owner>/<name> and JARVIS_TEST_PR=<n> (a planted \
                 open PR with Copilot's review and its thread) to run claim {claim}"
            );
            return None;
        };
        let client = client().await;
        let data = read(
            &client,
            &format!("{claim}: PR read"),
            "ClaimPr",
            PR_NODE,
            json!({ "owner": owner, "name": name, "number": number }),
        )
        .await?;
        let pr = data["repository"]["pullRequest"].clone();
        let (Some(id), Some(head), Some(repository_id)) = (
            pr["id"].as_str().map(str::to_owned),
            pr["headRefOid"].as_str().map(str::to_owned),
            data["repository"]["id"].as_str().map(str::to_owned),
        ) else {
            panic!("the planted PR did not read: {pr}");
        };
        assert_eq!(pr["state"], "OPEN", "the planted PR must be open");
        fact(
            &format!("{claim}: PR [state, mergeable, mergeStateStatus, rateLimit.cost]"),
            json!([
                pr["state"],
                pr["mergeable"],
                pr["mergeStateStatus"],
                data["rateLimit"]["cost"]
            ]),
        );
        Some(Self {
            client,
            owner,
            name,
            number,
            repository_id,
            id,
            head,
            pr,
        })
    }

    /// The PR's `state`, `updatedAt`, `mergeable` and `mergeStateStatus` now.
    async fn state(&self, label: &str) -> Value {
        read(
            &self.client,
            label,
            "ClaimPrState",
            PR_STATE,
            json!({ "id": self.id }),
        )
        .await
        .map_or(Value::Null, |data| data["node"].clone())
    }

    /// The `reviewRequests` now, printed under `label`.
    async fn review_requests(&self, label: &str) -> Value {
        let data = read(
            &self.client,
            label,
            "ClaimPr",
            PR_NODE,
            json!({ "owner": self.owner, "name": self.name, "number": self.number }),
        )
        .await;
        let nodes = data.map_or(Value::Null, |data| {
            data["repository"]["pullRequest"]["reviewRequests"]["nodes"].clone()
        });
        fact(label, &nodes);
        nodes
    }
}

#[tokio::test]
#[ignore = "reads a real GitHub test pull request and sends a refused merge; run by hand"]
async fn claim_a_merge_refuses_a_moved_head() {
    let Some(pull) = Pull::of_env("A").await else {
        return;
    };
    let (inputs, _) = type_fields(
        &pull.client,
        "A: MergePullRequestInput",
        "MergePullRequestInput",
    )
    .await;
    let has_expected = inputs
        .iter()
        .any(|field| field["name"] == "expectedHeadOid");
    fact("A: MergePullRequestInput has expectedHeadOid", has_expected);
    if !has_expected {
        // Without the field the mutation would merge for real: send nothing.
        fact("A", "no expectedHeadOid: nothing sent");
        return;
    }
    fact("A: the real head", &pull.head);
    let sent = write(
        &pull.client,
        "A: mergePullRequest with a wrong expectedHeadOid",
        "ClaimMerge",
        MERGE_PR,
        json!({ "input": {
            "pullRequestId": pull.id,
            "expectedHeadOid": WRONG_HEAD,
            "mergeMethod": "SQUASH",
        }}),
    )
    .await;
    fact("A: the answer's data", sent.unwrap_or(Value::Null));
    let after = pull.state("A: the PR after").await;
    assert_eq!(
        after["state"], "OPEN",
        "the refused merge must leave the PR open"
    );
}

/// The mutation that sets a thread resolved or not.
fn toggle(to_resolved: bool) -> (&'static str, &'static str) {
    if to_resolved {
        ("ClaimResolve", RESOLVE_THREAD)
    } else {
        ("ClaimUnresolve", UNRESOLVE_THREAD)
    }
}

#[tokio::test]
#[ignore = "writes to a real GitHub test pull request and undoes it; run by hand"]
async fn claim_b_resolve_and_unresolve_a_thread() {
    let Some(pull) = Pull::of_env("B").await else {
        return;
    };
    let Some(thread) = pull.pr["reviewThreads"]["nodes"].get(0).cloned() else {
        fact("B", "the PR has no review thread: nothing to resolve");
        return;
    };
    let id = thread["id"].as_str().unwrap_or_default().to_owned();
    let was_resolved = thread["isResolved"] == true;
    fact(
        "B: the thread [id, isResolved, opener]",
        json!([id, was_resolved, thread["comments"]["nodes"][0]["author"]]),
    );
    let (operation, query) = toggle(!was_resolved);
    write(
        &pull.client,
        "B: the toggle",
        operation,
        query,
        json!({ "input": { "threadId": id } }),
    )
    .await;
    let read_first = read(
        &pull.client,
        "B: thread after the toggle",
        "ClaimThread",
        THREAD_STATE,
        json!({ "id": id }),
    )
    .await;
    // The undo, before any assertion.
    let (operation, query) = toggle(was_resolved);
    write(
        &pull.client,
        "B: the undo",
        operation,
        query,
        json!({ "input": { "threadId": id } }),
    )
    .await;
    let read_back = read(
        &pull.client,
        "B: thread after the undo",
        "ClaimThread",
        THREAD_STATE,
        json!({ "id": id }),
    )
    .await;
    assert_eq!(
        read_first.map(|data| data["node"]["isResolved"].clone()),
        Some(json!(!was_resolved)),
        "the toggle did not take"
    );
    assert_eq!(
        read_back.map(|data| data["node"]["isResolved"].clone()),
        Some(json!(was_resolved)),
        "the undo left the thread changed (restore it by hand)"
    );
}

/// Reviewer node ids by the input field they go in: users, bots, teams.
type Reviewers = (Vec<String>, Vec<String>, Vec<String>);

/// The ids of the requested reviewers.
fn requested_ids(requests: &Value) -> Reviewers {
    let (mut users, mut bots, mut teams) = (Vec::new(), Vec::new(), Vec::new());
    for node in requests.as_array().into_iter().flatten() {
        let reviewer = &node["requestedReviewer"];
        let Some(id) = reviewer["id"].as_str() else {
            continue;
        };
        match reviewer["__typename"].as_str() {
            Some("User") => users.push(id.to_owned()),
            Some("Bot") => bots.push(id.to_owned()),
            Some("Team") => teams.push(id.to_owned()),
            _ => {}
        }
    }
    (users, bots, teams)
}

/// One `requestReviews` input restricted to the fields the introspected type has.
fn review_input(
    fields: &[String],
    pr: &str,
    (users, bots, teams): &Reviewers,
    union: bool,
) -> Value {
    let mut input = serde_json::Map::new();
    let mut put = |name: &str, value: Value| {
        if fields.iter().any(|field| field == name) {
            input.insert(name.to_owned(), value);
        }
    };
    put("pullRequestId", json!(pr));
    put("userIds", json!(users));
    put("botIds", json!(bots));
    put("teamIds", json!(teams));
    put("union", json!(union));
    Value::Object(input)
}

#[tokio::test]
#[ignore = "writes review requests to a real GitHub test pull request and restores them; run by hand"]
#[expect(
    clippy::too_many_lines,
    reason = "one claim's steps, read in the order they run"
)]
async fn claim_c_request_reviews_and_copilot() {
    let Some(pull) = Pull::of_env("C").await else {
        return;
    };
    let (inputs, _) = type_fields(
        &pull.client,
        "C: RequestReviewsInput",
        "RequestReviewsInput",
    )
    .await;
    let fields: Vec<String> = inputs
        .iter()
        .filter_map(|field| field["name"].as_str().map(str::to_owned))
        .collect();
    fact("C: RequestReviewsInput fields", format!("{fields:?}"));
    let mutations = read(
        &pull.client,
        "C: introspection",
        "Claim11Mutations",
        MUTATIONS,
        json!({}),
    )
    .await;
    let names: Vec<String> = mutations
        .as_ref()
        .and_then(|data| data["__type"]["fields"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|field| field["name"].as_str())
        .filter(|name| name.to_ascii_lowercase().contains("review"))
        .map(str::to_owned)
        .collect();
    fact(
        "C: Mutation fields matching /review/i",
        format!("{names:?}"),
    );
    fact(
        "C: [requestReviewsByLogin, botIds] present",
        json!([
            names.iter().any(|name| name == "requestReviewsByLogin"),
            fields.iter().any(|field| field == "botIds")
        ]),
    );

    // What is requested now is what the undo restores (`union: false` replaces the set).
    let before = requested_ids(&pull.review_requests("C: reviewRequests before").await);
    let reviews = pull.pr["latestReviews"]["nodes"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let author_id = |review: &&Value, kind: &str| {
        (review["author"]["__typename"] == kind)
            .then(|| review["author"]["id"].as_str().map(str::to_owned))
            .flatten()
    };
    // Copilot: a Bot who reviewed. A person who approved an older head: another account.
    let copilot = reviews.iter().find_map(|review| author_id(&review, "Bot"));
    let approver = reviews
        .iter()
        .filter(|review| {
            review["state"] == "APPROVED" && review["commit"]["oid"] != json!(pull.head)
        })
        .find_map(|review| author_id(&review, "User"));
    fact("C: the bot reviewer's id found", copilot.is_some());
    fact(
        "C: an older-head approver",
        approver
            .as_deref()
            .map_or("none: not checked: one account", |_| "found"),
    );

    let mut tries: Vec<(&str, Reviewers)> = Vec::new();
    if let Some(bot) = copilot {
        tries.push(("Copilot by botIds", (Vec::new(), vec![bot], Vec::new())));
    }
    if let Some(user) = approver {
        tries.push((
            "the older-head approver by userIds",
            (vec![user], Vec::new(), Vec::new()),
        ));
    }
    for (label, set) in tries {
        write(
            &pull.client,
            &format!("C: request {label}"),
            "ClaimRequest",
            REQUEST_REVIEWS,
            json!({ "input": review_input(&fields, &pull.id, &set, true) }),
        )
        .await;
        pull.review_requests(&format!("C: reviewRequests after {label}"))
            .await;
        // The undo: the set read before, replacing.
        write(
            &pull.client,
            "C: the undo",
            "ClaimRequest",
            REQUEST_REVIEWS,
            json!({ "input": review_input(&fields, &pull.id, &before, false) }),
        )
        .await;
    }
    let after = requested_ids(
        &pull
            .review_requests("C: reviewRequests after the undo")
            .await,
    );
    assert_eq!(
        after, before,
        "the undo left a different set of review requests (restore it by hand)"
    );
}

/// The PR's `updatedAt` now, printed under `label`.
async fn updated_at(pull: &Pull, label: &str) -> Value {
    let state = pull.state(label).await;
    fact(&format!("{label}: updatedAt"), &state["updatedAt"]);
    state["updatedAt"].clone()
}

#[tokio::test]
#[ignore = "writes a thread reply, a resolve and a check re-run to a real test pull request and undoes them; run by hand"]
#[expect(
    clippy::too_many_lines,
    reason = "one claim's steps, read in the order they run"
)]
async fn claim_d_costs_and_updated_at() {
    let Some(pull) = Pull::of_env("D").await else {
        return;
    };
    let vars = json!({ "owner": pull.owner, "name": pull.name, "number": pull.number });
    let facts = read(
        &pull.client,
        "D: PrFacts",
        "ClaimPrFacts",
        PR_FACTS_COST,
        vars.clone(),
    )
    .await;
    fact(
        "D: PrFacts rateLimit.cost",
        facts.map_or(Value::Null, |data| data["rateLimit"]["cost"].clone()),
    );
    for aliases in [1, 10] {
        let query = probe_pulls(aliases);
        let probe = read(
            &pull.client,
            &format!("D: ProbePulls x{aliases}"),
            "ClaimProbePulls",
            &query,
            vars.clone(),
        )
        .await;
        fact(
            &format!("D: ProbePulls x{aliases} rateLimit.cost"),
            probe.map_or(Value::Null, |data| data["rateLimit"]["cost"].clone()),
        );
    }
    fact(
        "D: mergeable right after a push",
        "not run here: the controller pushes by hand",
    );

    let Some(thread) = pull.pr["reviewThreads"]["nodes"].get(0).cloned() else {
        fact(
            "D",
            "the PR has no review thread: reply and resolve not run",
        );
        return;
    };
    let thread_id = thread["id"].as_str().unwrap_or_default().to_owned();
    let was_resolved = thread["isResolved"] == true;
    let t0 = updated_at(&pull, "D: before any write").await;

    // A reply, deleted at once after `updatedAt` is read.
    let reply = write(
        &pull.client,
        "D: thread reply",
        "ClaimReply",
        THREAD_REPLY,
        json!({ "input": {
            "pullRequestReviewThreadId": thread_id,
            "body": "Claim D: a scratch reply the test deletes at once.",
        }}),
    )
    .await;
    let reply_id = reply
        .as_ref()
        .and_then(|data| data["addPullRequestReviewThreadReply"]["comment"]["id"].as_str())
        .map(str::to_owned);
    let t1 = updated_at(&pull, "D: after the reply").await;
    if let Some(id) = &reply_id {
        write(
            &pull.client,
            "D: delete the reply",
            "ClaimDeleteReply",
            DELETE_REVIEW_COMMENT,
            json!({ "input": { "id": id } }),
        )
        .await;
    }

    // A resolve (an unresolve for a resolved thread), then back.
    let (operation, query) = toggle(!was_resolved);
    write(
        &pull.client,
        "D: toggle the thread",
        operation,
        query,
        json!({ "input": { "threadId": thread_id } }),
    )
    .await;
    let t2 = updated_at(&pull, "D: after the toggle").await;
    let (operation, query) = toggle(was_resolved);
    write(
        &pull.client,
        "D: undo the toggle",
        operation,
        query,
        json!({ "input": { "threadId": thread_id } }),
    )
    .await;

    // A check run's completion: re-request the head's first check suite, then poll.
    let suite = pull.pr["commits"]["nodes"][0]["commit"]["checkSuites"]["nodes"]
        .get(0)
        .and_then(|suite| suite["id"].as_str())
        .map(str::to_owned);
    let t3 = updated_at(&pull, "D: before the check re-run").await;
    let mut moved_by_check = false;
    if let Some(suite) = suite {
        write(
            &pull.client,
            "D: re-request a check suite",
            "ClaimRerun",
            RERUN_SUITE,
            json!({ "input": { "repositoryId": pull.repository_id, "checkSuiteId": suite }}),
        )
        .await;
        for _ in 0..24 {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            let now = updated_at(&pull, "D: polling after the re-run").await;
            if now != t3 {
                moved_by_check = true;
                break;
            }
        }
    } else {
        fact("D", "no check suite on the head: the re-run is not checked");
    }
    fact(
        "D: updatedAt moved by [reply, toggle, check re-run]",
        json!([t1 != t0, t2 != t1, moved_by_check]),
    );
}

#[tokio::test]
#[ignore = "closes a real GitHub test issue and reopens it; run by hand"]
async fn claim_e_close_and_reopen() {
    let (Some((owner, name)), Some(number)) = (
        repo_of_env(),
        env::var("JARVIS_TEST_ISSUE")
            .ok()
            .and_then(|number| number.parse::<i64>().ok()),
    ) else {
        eprintln!(
            "skipped: set JARVIS_TEST_REPO=<owner>/<name> and JARVIS_TEST_ISSUE=<n> (an open \
             issue of the test repository) to run claim E"
        );
        return;
    };
    let client = client().await;
    let (inputs, _) = type_fields(&client, "E: CloseIssueInput", "CloseIssueInput").await;
    fact("E: CloseIssueInput fields", Value::from(inputs));
    let issue = read(
        &client,
        "E: issue read",
        "ClaimIssue",
        ISSUE_NODE,
        json!({ "owner": owner, "name": name, "number": number }),
    )
    .await
    .map_or(Value::Null, |data| data["repository"]["issue"].clone());
    let Some(id) = issue["id"].as_str() else {
        panic!("the test issue did not read: {issue}");
    };
    assert_eq!(issue["state"], "OPEN", "the test issue must be open");
    let closed = write(
        &client,
        "E: closeIssue with stateReason",
        "ClaimClose",
        CLOSE_ISSUE_REASON,
        json!({ "input": { "issueId": id, "stateReason": "COMPLETED" }}),
    )
    .await;
    // The undo, before any assertion.
    let reopened = write(
        &client,
        "E: reopenIssue",
        "ClaimReopen",
        REOPEN_ISSUE,
        json!({ "input": { "issueId": id }}),
    )
    .await;
    assert_eq!(
        closed.map(|data| data["closeIssue"]["issue"]["state"].clone()),
        Some(json!("CLOSED")),
        "closeIssue did not close"
    );
    assert_eq!(
        reopened.map(|data| data["reopenIssue"]["issue"]["state"].clone()),
        Some(json!("OPEN")),
        "reopenIssue did not reopen (reopen the issue by hand)"
    );
}
