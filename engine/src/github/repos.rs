//! Pick from GitHub's read (user-flow P5, C10): the token's user's repositories, one call of
//! cost 1 (`ViewerRepositories`, at most 100, newest push first). The push right of one
//! repository is `RepoCheck`'s `viewerPermission` ([`super::issue::repo_check`], D13). Both run
//! as every read does, under the write guard too.

use serde::Deserialize;
use serde_json::json;

use super::board::{Spent, graphql_as};
use super::{GithubClient, ReadError, required};
use crate::domain::repo_setup::ListedRepo;
use crate::domain::{CallKind, RepoName};

const VIEWER_REPOSITORIES: &str = include_str!("queries/viewer_repositories.graphql");

#[derive(Deserialize)]
struct ViewerData {
    viewer: WireViewer,
}

#[derive(Deserialize)]
struct WireViewer {
    repositories: crate::domain::Nodes<Option<WireRepo>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireRepo {
    name_with_owner: String,
    viewer_permission: Option<String>,
    is_private: bool,
    is_archived: bool,
}

/// The token's user's repositories (`ViewerRepositories`, C10), in GitHub's order: newest push
/// first, at most 100. A node whose name is no repository name is left out.
///
/// # Errors
/// [`ReadError::Wait`] while GitHub is limited or unreachable; [`ReadError::Permanent`] when
/// it refuses the query or answers no viewer.
pub async fn viewer_repositories(client: &GithubClient) -> Result<Vec<ListedRepo>, ReadError> {
    let answer: super::GraphqlData<ViewerData> = graphql_as(
        client,
        &mut Spent::new(CallKind::UserRead),
        "ViewerRepositories",
        VIEWER_REPOSITORIES,
        json!({}),
    )
    .await?;
    let viewer = required(answer, |data| Some(data.viewer), || "no viewer".to_owned())?;
    Ok(viewer
        .repositories
        .nodes
        .into_iter()
        .flatten()
        .filter_map(|node| {
            Some(ListedRepo {
                repo: RepoName::new(&node.name_with_owner).ok()?,
                permission: node.viewer_permission,
                private: node.is_private,
                archived: node.is_archived,
            })
        })
        .collect())
}
