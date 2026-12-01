//! The split of the user's part (the engine's issue #37): a sub-issue linked to its parent
//! (`AddSubIssue`), an issue's card added to a project (`AddProjectItem` of an issue), and a
//! card's iteration read (`CardIteration`) and set (`SetIteration`), all on the served answers.

use serde_json::{Map, Value, json};

use super::{
    FakeState, IssueRef, PROJECT_ITEMS_OPERATION, Route, USER_ID_PREFIX, for_each_object_mut,
    iso8601, not_found_at, now_secs,
};

/// The sub-issue mutation (`addSubIssue`).
pub(super) const ADD_SUB_ISSUE_OPERATION: &str = "AddSubIssue";
/// A card's iteration read (`node(id:)` of a project item).
pub(super) const CARD_ITERATION_OPERATION: &str = "CardIteration";
/// A card's iteration set (`updateProjectV2ItemFieldValue` with an `iterationId`).
pub(super) const SET_ITERATION_OPERATION: &str = "SetIteration";

/// The id of an iteration value a fixture names by its title only.
fn iteration_id_of(value: &Value) -> Value {
    value.get("iterationId").cloned().unwrap_or_else(|| {
        json!(format!(
            "IT_{}",
            value["title"]
                .as_str()
                .unwrap_or_default()
                .replace(' ', "_")
        ))
    })
}

/// A `createIssue`'s `assigneeIds` as its `assignees` nodes: each a user id `U_<login>`; any
/// other id does not resolve, and nothing is opened.
pub(super) fn assignees_of(variables: &Map<String, Value>) -> Result<Vec<Value>, Value> {
    let ids = variables.get("assigneeIds").and_then(Value::as_array);
    ids.into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|id| {
            id.strip_prefix(USER_ID_PREFIX)
                .filter(|login| !login.is_empty())
                .map(|login| json!({ "login": login }))
                .ok_or_else(|| not_found_at("createIssue", id))
        })
        .collect()
}

/// The text of `variables[key]`, empty when absent.
fn text<'a>(variables: &'a Map<String, Value>, key: &str) -> &'a str {
    variables.get(key).and_then(Value::as_str).unwrap_or("")
}

impl FakeState {
    /// `addSubIssue`: the sub-issue added once to the `subIssues` of every served answer of the
    /// parent (its `subIssuesSummary.total` one more, its `updatedAt` moved, as GitHub's
    /// timeline event moves it), and the parent set as the sub-issue's `parent`.
    pub(super) fn add_sub_issue(&mut self, variables: &Map<String, Value>) -> Result<Value, Value> {
        let (issue_id, child_id) = (text(variables, "issueId"), text(variables, "subIssueId"));
        let Some((repo, number)) = self.issue_of_id(issue_id) else {
            return Err(not_found_at("addSubIssue", issue_id));
        };
        let Some((child_repo, child_number)) = self.issue_of_id(child_id) else {
            return Err(not_found_at("addSubIssue", child_id));
        };
        let (parent_key, child_key) = (
            format!("{repo}#{number}"),
            format!("{child_repo}#{child_number}"),
        );
        let parent =
            IssueRef::parse(&parent_key).map_err(|_| not_found_at("addSubIssue", issue_id))?;
        let child =
            IssueRef::parse(&child_key).map_err(|_| not_found_at("addSubIssue", child_id))?;
        let node = json!({ "number": child_number, "repository": { "nameWithOwner": child_repo } });
        let parent_link = json!({
            "number": number,
            "url": format!("https://github.com/{repo}/issues/{number}"),
        });
        let stamp = now_secs().max(self.last_edit + 1);
        self.last_edit = stamp;
        for served in self.routes.values_mut().flatten() {
            for_each_object_mut(&mut served.canned.body, &mut |object| {
                if child.is(object) && object.contains_key("parent") {
                    object.insert("parent".to_owned(), parent_link.clone());
                }
                if !parent.is(object) {
                    return;
                }
                let Some(nodes) = object
                    .get_mut("subIssues")
                    .and_then(|sub_issues| sub_issues.get_mut("nodes"))
                    .and_then(Value::as_array_mut)
                else {
                    return;
                };
                let linked = nodes.iter().any(|known| {
                    known["number"] == node["number"]
                        && known["repository"]["nameWithOwner"]
                            == node["repository"]["nameWithOwner"]
                });
                if linked {
                    return;
                }
                nodes.push(node.clone());
                if let Some(total) = object
                    .get_mut("subIssuesSummary")
                    .and_then(|summary| summary.get_mut("total"))
                {
                    *total = json!(total.as_u64().unwrap_or_default() + 1);
                }
                if let Some(slot) = object.get_mut("updatedAt") {
                    *slot = json!(iso8601(stamp));
                }
            });
        }
        Ok(json!({ "data": { "addSubIssue": { "issue": { "id": issue_id } } } }))
    }

    /// `addProjectV2ItemById` of an issue: its card (`PVTI_<issue id>`, no field value) added
    /// once to the first served `ProjectItems` page of the project, so the next scope read
    /// and probe list it; none when no served page is of that project.
    pub(super) fn add_issue_card(&mut self, project: &str, content: &str) -> Option<Value> {
        let (repo, number) = self.issue_of_id(content)?;
        let title = self
            .served_issue(&repo, number)
            .and_then(|issue| issue.get("title").cloned())
            .unwrap_or(Value::Null);
        let card_id = format!("PVTI_{content}");
        let card = json!({
            "id": card_id,
            "type": "ISSUE",
            "isArchived": false,
            "content": {
                "__typename": "Issue",
                "number": number,
                "title": title,
                "state": "OPEN",
                "url": format!("https://github.com/{repo}/issues/{number}"),
                "updatedAt": iso8601(now_secs()),
                "repository": { "nameWithOwner": repo },
            },
            "fieldValues": { "nodes": [] },
        });
        let pages = self
            .routes
            .get_mut(&Route::Graphql(PROJECT_ITEMS_OPERATION.to_owned()))?;
        let page = pages.iter_mut().find(|served| {
            served.canned.body["data"]["repositoryOwner"]["projectV2"]["id"] == project
        })?;
        let nodes = page.canned.body["data"]["repositoryOwner"]["projectV2"]["items"]["nodes"]
            .as_array_mut()?;
        if !nodes.iter().any(|node| node["id"] == card_id.as_str()) {
            nodes.push(card);
        }
        Some(json!({ "data": { "addProjectV2ItemById": { "item": { "id": card_id } } } }))
    }

    /// The served cards of every project, each with its fields' values.
    fn cards(&self) -> impl Iterator<Item = &Value> {
        self.routes
            .get(&Route::Graphql(PROJECT_ITEMS_OPERATION.to_owned()))
            .into_iter()
            .flatten()
            .filter_map(|served| {
                served.canned.body["data"]["repositoryOwner"]["projectV2"]["items"]["nodes"]
                    .as_array()
            })
            .flatten()
    }

    /// `CardIteration`: the served card's iteration values, each with its `iterationId` (a
    /// fixture that has none gets `IT_<title>`); `node: null` for a card the fake does not
    /// serve.
    pub(super) fn card_iteration(&self, variables: &Map<String, Value>) -> Value {
        let card = text(variables, "card");
        let Some(found) = self.cards().find(|node| node["id"] == card) else {
            return json!({ "data": { "node": null } });
        };
        let nodes: Vec<Value> = found["fieldValues"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|value| value["__typename"] == "ProjectV2ItemFieldIterationValue")
            .map(|value| {
                json!({
                    "__typename": "ProjectV2ItemFieldIterationValue",
                    "iterationId": iteration_id_of(value),
                    "title": value["title"],
                    "field": { "id": value["field"]["id"] },
                })
            })
            .collect();
        json!({ "data": { "node": { "fieldValues": { "nodes": nodes } } } })
    }

    /// `updateProjectV2ItemFieldValue` with an `iterationId`: the card's iteration value set
    /// to the served iteration of that id (its title, from any card that has it).
    pub(super) fn set_iteration(&mut self, variables: &Map<String, Value>) -> Result<Value, Value> {
        let (item, field, iteration) = (
            text(variables, "itemId"),
            text(variables, "fieldId"),
            text(variables, "iterationId"),
        );
        let Some(value) = self
            .cards()
            .flat_map(|card| {
                card["fieldValues"]["nodes"]
                    .as_array()
                    .into_iter()
                    .flatten()
            })
            .find(|value| {
                value["__typename"] == "ProjectV2ItemFieldIterationValue"
                    && iteration_id_of(value) == iteration
            })
            .cloned()
        else {
            return Err(not_found_at("updateProjectV2ItemFieldValue", iteration));
        };
        let mut set = false;
        let pages = self
            .routes
            .get_mut(&Route::Graphql(PROJECT_ITEMS_OPERATION.to_owned()))
            .map_or(&mut [][..], Vec::as_mut_slice);
        for served in pages {
            for_each_object_mut(&mut served.canned.body, &mut |object| {
                if object.get("id").and_then(Value::as_str) != Some(item) {
                    return;
                }
                let Some(nodes) = object
                    .get_mut("fieldValues")
                    .and_then(|values| values.get_mut("nodes"))
                    .and_then(Value::as_array_mut)
                else {
                    return;
                };
                nodes.retain(|known| known["field"]["id"] != field);
                nodes.push(value.clone());
                set = true;
            });
        }
        if !set {
            return Err(not_found_at("updateProjectV2ItemFieldValue", item));
        }
        Ok(
            json!({ "data": { "updateProjectV2ItemFieldValue": { "projectV2Item": { "id": item } } } }),
        )
    }
}
