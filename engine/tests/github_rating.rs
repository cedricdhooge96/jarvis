//! The rating facts read against the fake GitHub: one issue's text, comments, parent, blockers,
//! linked PRs and the board's named fields, in one `ReadRatingFacts` query whose owner, name
//! and number go in `variables`.

#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
#[path = "common/github_client.rs"]
mod github_client;

use std::collections::BTreeMap;

use github_client::{client, fake_serving};
use jarvis_engine::domain::{
    CallKind, ChangedFile, Comment, IssueKey, IssueState, LinkedPrFacts, ParentFacts,
    PullRequestState, RatingFacts, RepoName, linked_pr_of, text_hash,
};
use jarvis_engine::github::{ReadError, ScopeItem, read_issues, read_rating_facts};
use serde_json::{Value, json};
use testkit::github::{FakeGithub, IssueComment, IssueEdit, RecordedRequest};

const FACTS: &str = "rating-facts-acme-demo.graphql.json";
const ISSUES: &str = "issues-acme-demo.graphql.json";
/// The board's project, as `BoardIds::project_id` names it.
const BOARD: &str = "PVT_kwDOAcme7";
/// Another project the issue is on.
const OTHER: &str = "PVT_kwDOAcme9";

fn key(number: u32) -> IssueKey {
    IssueKey {
        repo: RepoName::new("acme/demo").unwrap(),
        number,
    }
}

/// The acme Setup's board field names.
fn named() -> Vec<String> {
    vec!["Size".to_owned(), "Release".to_owned()]
}

fn fields(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

fn comment(author: Option<&str>, body: &str) -> Comment {
    Comment {
        author: author.map(str::to_owned),
        body: body.to_owned(),
    }
}

fn rating_requests(fake: &FakeGithub) -> Vec<RecordedRequest> {
    fake.requests()
        .into_iter()
        .filter(|request| {
            request.path == "/graphql"
                && request.body.as_ref().map(|body| &body["operationName"])
                    == Some(&Value::from("ReadRatingFacts"))
        })
        .collect()
}

async fn read(fake: &FakeGithub, number: u32, project: Option<&str>) -> RatingFacts {
    read_rating_facts(
        &client(fake),
        &key(number),
        &named(),
        project,
        CallKind::UserRead,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn the_facts_read_carries_comments_parent_body_and_the_named_fields() {
    let fake = fake_serving(&[FACTS]);

    let facts = read(&fake, 101, Some(BOARD)).await;

    assert_eq!(facts.title, "Invoices");
    assert_eq!(
        facts.body,
        "Send each customer one invoice a month.\n\nNumber the invoices per calendar year."
    );
    assert_eq!(facts.issue_type.as_deref(), Some("Feature"));
    assert_eq!(facts.state, IssueState::Open);
    assert_eq!(
        facts.comments,
        [
            comment(Some("reviewer-a"), "Per calendar year or per fiscal year?"),
            comment(
                Some("github-actions[bot]"),
                "This issue has had no activity for 14 days."
            ),
            comment(None, "Calendar year, as the body says."),
        ]
    );
    assert_eq!(
        facts.parent,
        Some(ParentFacts {
            number: 100,
            title: "Billing v2".to_owned(),
            body: "Billing moves to the new ledger: invoices, invoice PDFs and payment reminders."
                .to_owned(),
            url: "https://github.com/acme/demo/issues/100".to_owned(),
        })
    );
    let blockers: Vec<(u32, IssueState)> = facts
        .blocked_by
        .iter()
        .map(|blocker| (blocker.number, blocker.state))
        .collect();
    assert_eq!(blockers, [(104, IssueState::Closed)]);
    let prs: Vec<(&str, PullRequestState, bool, &str)> = facts
        .linked_prs
        .iter()
        .map(|pr| {
            (
                pr.link.url.as_str(),
                pr.link.state,
                pr.link.is_draft,
                pr.link.head_ref_name.as_str(),
            )
        })
        .collect();
    assert_eq!(
        prs,
        [(
            "https://github.com/acme/demo/pull/41",
            PullRequestState::Open,
            true,
            "feat/invoices"
        )]
    );
    // A number as the board read renders it (`3`, not `3.0`); a field no Setup names, such
    // as `Status`, is not kept.
    assert_eq!(
        facts.fields,
        fields(&[("Release", "release-12"), ("Size", "3")])
    );
}

#[tokio::test]
async fn only_the_boards_project_item_gives_fields() {
    let fake = fake_serving(&[FACTS]);

    let board = read(&fake, 101, Some(BOARD)).await;
    let other = read(&fake, 101, Some(OTHER)).await;
    let none = read(&fake, 101, None).await;
    let unknown = read(&fake, 101, Some("PVT_kwDOGlobex1")).await;

    assert_eq!(
        board.fields,
        fields(&[("Release", "release-12"), ("Size", "3")])
    );
    assert_eq!(
        other.fields,
        fields(&[("Release", "release-9"), ("Size", "8")])
    );
    assert_eq!(none.fields, BTreeMap::new());
    assert_eq!(unknown.fields, BTreeMap::new());
    let only_release = read_rating_facts(
        &client(&fake),
        &key(101),
        &["Release".to_owned(), "Missing".to_owned()],
        Some(BOARD),
        CallKind::UserRead,
    )
    .await
    .unwrap();
    assert_eq!(only_release.fields, fields(&[("Release", "release-12")]));
}

#[tokio::test]
async fn a_bot_comment_does_not_change_the_hash() {
    let fake = fake_serving(&[FACTS]);
    let before = read(&fake, 101, Some(BOARD)).await;

    fake.edit_issue(
        "acme/demo#101",
        IssueEdit {
            // GraphQL's `Bot.login` has no `[bot]` suffix; its `__typename` says it is one.
            comment: Some(IssueComment {
                author: "dependabot".to_owned(),
                body: "Bumped the ledger client to 2.4.1.".to_owned(),
                bot: true,
            }),
            ..IssueEdit::default()
        },
    )
    .unwrap();
    let after = read(&fake, 101, Some(BOARD)).await;

    assert_eq!(after.comments.len(), before.comments.len() + 1);
    assert_eq!(
        after.comments.last().unwrap().author.as_deref(),
        Some("dependabot[bot]")
    );
    assert_eq!(text_hash(&after), text_hash(&before));
    let without_bots = RatingFacts {
        comments: before
            .comments
            .iter()
            .filter(|comment| comment.author.as_deref() != Some("github-actions[bot]"))
            .cloned()
            .collect(),
        ..before.clone()
    };
    assert_eq!(text_hash(&without_bots), text_hash(&before));
}

#[tokio::test]
async fn an_issue_the_token_cannot_see_is_a_permanent_error() {
    let fake = fake_serving(&[FACTS]);

    let failed = read_rating_facts(
        &client(&fake),
        &key(24),
        &named(),
        Some(BOARD),
        CallKind::UserRead,
    )
    .await;

    let Err(ReadError::Permanent(reason)) = &failed else {
        panic!("{failed:?}");
    };
    assert_eq!(
        reason,
        "acme/demo#24: Could not resolve to an Issue with the number of 24."
    );
}

#[tokio::test]
async fn an_edit_moves_updated_at_and_changes_the_hash() {
    let fake = fake_serving(&[FACTS, ISSUES]);
    let client = client(&fake);
    let item = ScopeItem {
        item_id: None,
        repo: Some(key(101).repo),
        n: Some(101),
        title: "acme/demo#101".to_owned(),
        fields: jarvis_engine::domain::BoardFields::default(),
        review: None,
    };
    let updated_at = |issues: &BTreeMap<IssueKey, Option<jarvis_engine::domain::Issue>>| {
        issues[&key(101)].as_ref().unwrap().updated_at.clone()
    };
    let before = read(&fake, 101, Some(BOARD)).await;
    let first = read_issues(&client, std::slice::from_ref(&item))
        .await
        .unwrap();

    fake.edit_issue(
        "acme/demo#101",
        IssueEdit {
            body: Some("Send each customer one invoice a quarter.".to_owned()),
            ..IssueEdit::default()
        },
    )
    .unwrap();
    let edited = read(&fake, 101, Some(BOARD)).await;
    let second = read_issues(&client, std::slice::from_ref(&item))
        .await
        .unwrap();
    fake.edit_issue(
        "acme/demo#101",
        IssueEdit {
            title: Some("Quarterly invoices".to_owned()),
            state: Some(testkit::github::IssueState::Closed),
            comment: Some(IssueComment {
                author: "reviewer-a".to_owned(),
                body: "Quarterly is fine.".to_owned(),
                bot: false,
            }),
            ..IssueEdit::default()
        },
    )
    .unwrap();
    let closed = read(&fake, 101, Some(BOARD)).await;
    let third = read_issues(&client, std::slice::from_ref(&item))
        .await
        .unwrap();

    assert_eq!(edited.body, "Send each customer one invoice a quarter.");
    assert_ne!(text_hash(&edited), text_hash(&before));
    assert_eq!(
        second[&key(101)].as_ref().unwrap().body,
        "Send each customer one invoice a quarter."
    );
    assert_ne!(updated_at(&second), updated_at(&first));
    assert_eq!(closed.title, "Quarterly invoices");
    assert_eq!(closed.state, IssueState::Closed);
    assert_eq!(
        closed.comments.last(),
        Some(&comment(Some("reviewer-a"), "Quarterly is fine."))
    );
    assert_ne!(text_hash(&closed), text_hash(&edited));
    assert_ne!(updated_at(&third), updated_at(&second));
    assert_eq!(third[&key(101)].as_ref().unwrap().state, IssueState::Closed);
}

#[tokio::test]
async fn the_owner_name_and_number_go_in_variables() {
    let fake = fake_serving(&[FACTS]);

    read(&fake, 101, Some(BOARD)).await;

    let sent = rating_requests(&fake);
    assert_eq!(sent.len(), 1);
    let body = sent[0].body.as_ref().unwrap();
    assert_eq!(
        body["variables"],
        json!({ "owner": "acme", "name": "demo", "number": 101, "withProject": true })
    );
    let query = body["query"].as_str().unwrap();
    assert!(query.contains("query ReadRatingFacts("), "{query}");
    for text in ["acme", "demo", "101", BOARD, "Release", "Size"] {
        assert!(!query.contains(text), "{text} in {query}");
    }
}

#[tokio::test]
async fn without_a_board_the_read_asks_no_project_items() {
    let fake = fake_serving(&[FACTS]);

    let facts = read(&fake, 101, None).await;
    read(&fake, 101, Some(BOARD)).await;

    assert_eq!(facts.fields, BTreeMap::new());
    assert_eq!(facts.title, "Invoices");
    let sent = rating_requests(&fake);
    let with_project: Vec<&Value> = sent
        .iter()
        .map(|request| &request.body.as_ref().unwrap()["variables"]["withProject"])
        .collect();
    assert_eq!(with_project, [&json!(false), &json!(true)]);
    let query = sent[0].body.as_ref().unwrap()["query"].as_str().unwrap();
    assert!(
        query.contains("projectItems(first: 20) @include(if: $withProject)"),
        "{query}"
    );
}

#[tokio::test]
async fn the_read_asks_the_newest_comments_and_keeps_them_oldest_first() {
    let fake = fake_serving(&[FACTS]);

    let facts = read(&fake, 101, Some(BOARD)).await;

    let query = rating_requests(&fake)[0].body.as_ref().unwrap()["query"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(query.contains("comments(last: 100)"), "{query}");
    assert!(query.contains("author { __typename login }"), "{query}");
    assert_eq!(
        facts.comments.first().unwrap().body,
        "Per calendar year or per fiscal year?"
    );
}

/// Gap b: an In Review Item's linked PR comes with its number, title, body and changed files,
/// in the same `ReadRatingFacts` query.
#[tokio::test]
async fn the_facts_read_carries_the_linked_prs_title_body_and_files() {
    let fake = fake_serving(&[FACTS]);

    let facts = read(&fake, 19, Some(BOARD)).await;

    let file = |path: &str, additions, deletions| ChangedFile {
        path: path.to_owned(),
        additions,
        deletions,
    };
    assert_eq!(
        linked_pr_of(&facts).map(|pr| &pr.facts),
        Some(&LinkedPrFacts {
            number: 42,
            title: "Paginate the report list".to_owned(),
            body: "Loads 50 reports a page with a cursor. The list keeps its sort order."
                .to_owned(),
            files: vec![
                file("src/reports/list.ts", 40, 12),
                file("src/reports/list.test.ts", 55, 0),
            ],
        })
    );
    let query = rating_requests(&fake)[0].body.as_ref().unwrap()["query"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        query
            .contains("number title body files(first: 100) { nodes { path additions deletions } }"),
        "{query}"
    );
}

/// Ruling R44: the read carries the repository's default branch and, for each linked PR,
/// whether its head branch is in the issue's own repository: a fork's is not, nor one whose
/// fork is gone.
#[tokio::test]
async fn the_facts_read_carries_the_default_branch_and_where_each_linked_prs_head_is() {
    let pr = |number: u32, head: Option<Value>| {
        let mut pr = json!({ "url": format!("https://github.com/acme/demo/pull/{number}"),
            "state": "OPEN", "isDraft": true, "headRefName": "main", "number": number,
            "title": "", "body": "", "files": { "nodes": [] } });
        if let Some(head) = head {
            pr["headRepository"] = head;
        }
        pr
    };
    let prs = json!([
        pr(40, None),
        pr(41, Some(json!({ "nameWithOwner": "contributor/demo" }))),
        pr(42, Some(Value::Null)),
        pr(43, Some(json!({ "nameWithOwner": "Acme/Demo" }))),
    ]);
    let fixture = json!({ "graphql": "ReadRatingFacts", "responses": [{
        "variables": { "owner": "acme", "name": "demo", "number": 30, "withProject": false },
        "body": { "data": { "repository": { "issue": {
            "number": 30, "url": "https://github.com/acme/demo/issues/30",
            "title": "Sort the list", "body": "", "issueType": null, "state": "OPEN",
            "comments": { "nodes": [] }, "parent": null, "blockedBy": { "nodes": [] },
            "closedByPullRequestsReferences": { "nodes": prs },
        } } } },
    }] });
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rating-facts-linked.graphql.json");
    std::fs::write(&path, fixture.to_string()).unwrap();
    let fake = FakeGithub::start().unwrap();
    fake.serve_file(&path).unwrap();

    let facts = read(&fake, 30, None).await;

    assert_eq!(facts.default_branch.as_deref(), Some("main"));
    let in_repository: Vec<(u32, bool)> = facts
        .linked_prs
        .iter()
        .map(|pr| (pr.facts.number, pr.in_repository))
        .collect();
    assert_eq!(
        in_repository,
        [(40, true), (41, false), (42, false), (43, true)]
    );
}
