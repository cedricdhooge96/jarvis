//! The prompt templates' fill (`prompt::compose` fills each agent step's frame with it).
//!
//! `fixtures/port-cases/template.json` holds the cases. A name without a value is refused,
//! so a missed value never reaches a Worker.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::{Captures, Regex};

/// A placeholder: `{name}`, a name of `[A-Za-z][A-Za-z0-9_]*`.
#[expect(
    clippy::expect_used,
    reason = "a fixed pattern; the shared port cases compile it on every test run"
)]
static PLACEHOLDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{([A-Za-z][A-Za-z0-9_]*)\}").expect("a valid pattern"));

/// Why a template could not be filled.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateError {
    /// The names the template holds without a value, once each, in the template's order.
    #[error("no value for {}", .0.iter().map(|name| format!("{{{name}}}")).collect::<Vec<_>>().join(" "))]
    Missing(Vec<String>),
}

/// The template with each `{name}` replaced by its value, in one pass: a value's own braces
/// are never filled again. A name without a value is an error naming it, never left in the
/// text.
///
/// # Errors
///
/// [`TemplateError::Missing`] with every name that has no value.
pub(crate) fn fill(
    template: &str,
    values: &BTreeMap<&str, String>,
) -> Result<String, TemplateError> {
    let mut missing: Vec<String> = Vec::new();
    let text = PLACEHOLDER.replace_all(template, |caps: &Captures<'_>| {
        let name = &caps[1];
        if let Some(value) = values.get(name) {
            value.clone()
        } else {
            if !missing.iter().any(|seen| seen == name) {
                missing.push(name.to_owned());
            }
            caps[0].to_owned()
        }
    });
    if missing.is_empty() {
        Ok(text.into_owned())
    } else {
        Err(TemplateError::Missing(missing))
    }
}

/// Every placeholder name the template holds, once each: what a prompt's test checks.
#[cfg(test)]
pub(crate) fn names(template: &str) -> std::collections::BTreeSet<String> {
    PLACEHOLDER
        .captures_iter(template)
        .map(|caps| caps[1].to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Cases {
        cases: Vec<Case>,
    }

    #[derive(Deserialize)]
    struct Case {
        name: String,
        template: String,
        values: BTreeMap<String, String>,
        text: String,
        missing: Vec<String>,
    }

    fn cases() -> Vec<Case> {
        let file: Cases =
            serde_json::from_str(include_str!("../../../fixtures/port-cases/template.json"))
                .unwrap();
        assert!(!file.cases.is_empty());
        file.cases
    }

    fn values(pairs: &BTreeMap<String, String>) -> BTreeMap<&str, String> {
        pairs.iter().map(|(k, v)| (k.as_str(), v.clone())).collect()
    }

    #[test]
    fn fill_gives_the_scripts_text_for_every_case() {
        for case in cases() {
            let filled = fill(&case.template, &values(&case.values));
            if case.missing.is_empty() {
                assert_eq!(filled, Ok(case.text), "{}", case.name);
            } else {
                assert_eq!(
                    filled,
                    Err(TemplateError::Missing(case.missing)),
                    "{}",
                    case.name
                );
            }
        }
    }

    #[test]
    fn a_missing_name_is_an_error_naming_it() {
        let filled = fill("Flow: {flow}; port {port}.", &BTreeMap::new());
        let error = filled.unwrap_err();
        assert_eq!(
            error,
            TemplateError::Missing(vec!["flow".to_owned(), "port".to_owned()])
        );
        assert_eq!(error.to_string(), "no value for {flow} {port}");
    }

    #[test]
    fn a_value_holding_braces_is_not_filled_again() {
        let values = BTreeMap::from([
            ("answers", "- keep {flow} and {missing}".to_owned()),
            ("flow", "standard".to_owned()),
        ]);
        assert_eq!(
            fill("{answers} / {flow}", &values),
            Ok("- keep {flow} and {missing} / standard".to_owned())
        );
    }

    #[test]
    fn the_worker_prompts_names_are_the_fills_values() {
        let expected: BTreeSet<String> = [
            "n",
            "repo",
            "clone",
            "answers",
            "design",
            "resume",
            "branch",
            "port",
            "extras",
            "issue",
            "pr_template",
            "reviewers",
            "copilot",
            "conflict",
            "editable",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(
            names(crate::domain::prompt::PromptStep::Implement.frame_text()),
            expected
        );
    }
}
