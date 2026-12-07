//! The source rules: what a batch's [`Source`] must name before any read, and the repositories
//! a batch covers before the source is read. The `newBatch` doc's `note` carries the wording to
//! the HUD.
//!
//! A source that is not an object, has an unknown `type` or a `view` that is no whole number
//! never reaches these rules: `Source` refuses it when the doc is read.
//! `fixtures/port-cases/scope.json` holds the cases.

// `regex!` hides an `expect` on its literal; it cannot fire: every literal here compiles on
// the first case of `errors_from_the_shared_cases`.
use regex::regex;

use super::github::Resource;
use super::workspace::Source;

/// The errors of a source, each worded for the user; none when it is valid.
#[must_use]
pub(crate) fn scope_errors(scope: &Source) -> Vec<String> {
    // JS's `\w` and `\d` are ASCII: spelled out, not Rust's Unicode classes.
    let project = regex!(r"^[0-9A-Za-z_.-]+/[0-9]+$");
    let reference = regex!(r"^[0-9A-Za-z_.-]+/[0-9A-Za-z_.-]+#[0-9]+$");
    let repository = regex!(r"^[0-9A-Za-z_.-]+/[0-9A-Za-z_.-]+$");
    let named = |filter: &Option<String>| filter.as_deref().is_some_and(|text| !text.is_empty());
    let unless = |ok: bool, error: &str| (!ok).then(|| error.to_owned());
    match scope {
        // `view` is a whole number by its type: "view: a number" is the reader's refusal now.
        Source::Iteration { project: name, .. } | Source::View { project: name, .. } => {
            unless(project.is_match(name), "project: owner/number")
                .into_iter()
                .collect()
        }
        Source::Epic { reference: name } => unless(reference.is_match(name), "ref: owner/repo#n")
            .into_iter()
            .collect(),
        Source::Label {
            repo,
            label,
            milestone,
            search,
        } => [
            unless(repository.is_match(repo), "repo: owner/repo"),
            unless(
                named(label) || named(milestone) || named(search),
                "a label, a milestone or a search",
            ),
        ]
        .into_iter()
        .flatten()
        .collect(),
        Source::List { refs } => unless(
            !refs.is_empty() && refs.iter().all(|name| reference.is_match(name)),
            "refs: a list of owner/repo#n",
        )
        .into_iter()
        .collect(),
        // It names nothing: the review search finds the PRs that request the user's review.
        Source::Reviews {} => Vec::new(),
    }
}

/// What a batch covers before the source is read: the repositories the source names,
/// each once in order, or `owner/*` for a project (its repositories are known only once read).
#[must_use]
pub(crate) fn scope_targets(scope: &Source) -> Vec<String> {
    let before =
        |text: &str, separator: char| text.split(separator).next().unwrap_or_default().to_owned();
    match scope {
        Source::Iteration { project, .. } | Source::View { project, .. } => {
            vec![format!("{}/*", before(project, '/'))]
        }
        Source::Epic { reference } => vec![before(reference, '#')],
        Source::Label { repo, .. } => vec![repo.clone()],
        Source::List { refs } => {
            let mut targets: Vec<String> = Vec::new();
            for target in refs.iter().map(|name| before(name, '#')) {
                if !targets.contains(&target) {
                    targets.push(target);
                }
            }
            targets
        }
        // Its repositories are known only once the review search reads them.
        Source::Reviews {} => Vec::new(),
    }
}

/// The budget a source's probe spends (spec §2, "Which API per scope"): REST for a repository's
/// issues by label or milestone, GraphQL for every other source (the review search too).
#[must_use]
pub(crate) fn probe_resource(scope: &Source) -> Resource {
    match scope {
        Source::Label { search, .. } if search.as_deref().is_none_or(str::is_empty) => {
            Resource::Core
        }
        _ => Resource::Graphql,
    }
}

#[cfg(test)]
mod tests {
    use super::{probe_resource, scope_errors, scope_targets};
    use crate::domain::{OldScope, Resource, Source};
    use serde_json::Value;

    /// A case's scope as a [`Source`]: the cases are written in the previous `Scope`'s words, which
    /// the store's migration reads the same way; a source the old `Scope` never had (`reviews`)
    /// in its own.
    fn source(case: &Value) -> Result<Source, serde_json::Error> {
        serde_json::from_value::<OldScope>(case.clone())
            .map(Source::from)
            .or_else(|_| serde_json::from_value::<Source>(case.clone()))
    }

    fn cases() -> Value {
        serde_json::from_str(include_str!("../../../fixtures/port-cases/scope.json")).unwrap()
    }

    /// A case marked `refused` is one `Scope` refuses to read: the engine never sees it.
    #[test]
    fn errors_from_the_shared_cases() {
        let cases = cases();
        let errors = cases["errors"].as_array().unwrap();
        assert!(errors.len() > 20);
        for case in errors {
            let expected: Vec<String> = serde_json::from_value(case["errors"].clone()).unwrap();
            if let Ok(scope) = source(&case["scope"]) {
                assert!(case.get("refused").is_none(), "{}", case["scope"]);
                assert_eq!(scope_errors(&scope), expected, "{}", case["scope"]);
            } else {
                assert_eq!(case["refused"], true, "{}", case["scope"]);
                assert!(!expected.is_empty(), "{}", case["scope"]);
            }
        }
    }

    #[test]
    fn targets_from_the_shared_cases() {
        for case in cases()["targets"].as_array().unwrap() {
            let scope = source(&case["scope"]).unwrap();
            let expected: Vec<String> = serde_json::from_value(case["targets"].clone()).unwrap();
            assert_eq!(scope_targets(&scope), expected, "{}", case["scope"]);
        }
    }

    #[test]
    fn a_label_scope_probes_rest_and_a_search_or_a_project_graphql() {
        let scope = |value: Value| source(&value).unwrap();
        let label = scope(serde_json::json!({"type": "repo", "repo": "acme/api", "label": "bug"}));
        let search =
            scope(serde_json::json!({"type": "repo", "repo": "acme/api", "search": "is:open"}));
        let project = scope(serde_json::json!({"type": "project", "project": "acme/7"}));
        let reviews = scope(serde_json::json!({"type": "reviews"}));
        assert_eq!(probe_resource(&label), Resource::Core);
        assert_eq!(probe_resource(&search), Resource::Graphql);
        assert_eq!(probe_resource(&project), Resource::Graphql);
        assert_eq!(probe_resource(&reviews), Resource::Graphql);
    }
}
