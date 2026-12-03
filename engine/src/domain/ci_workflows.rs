//! Whether a repository runs CI on a push to a PR (issue #152): the head's GitHub Actions
//! workflows (`.github/workflows/*.yml`, read with the PR's facts) that a `pull_request` (or
//! `pull_request_target`) push starts. Two reads of a head with zero checks then mean "CI did
//! not start", not "the repository runs no CI" (Ruling R47's bound, `pr_merge::no_checks_line`).
//!
//! The engine has no YAML crate, so [`runs_on_a_pr_push`] reads the one key it needs, `on:`, by
//! its lines: a scalar (`on: pull_request`), a one-line list (`on: [push, pull_request]`) or a
//! block of events, each a `- name` or a `name:` with its filters. A workflow counts only when
//! nothing may hold it back on a push to a PR onto `base`: no `paths` or `paths-ignore` filter, a
//! `types` filter (if any) that holds `synchronize`, and branch filters that let `base` through.
//! Whatever it cannot read counts as no CI, as before this rule.
//!
//! [`ci_on_a_reopen`] names, by the same reading, those a reopen of the PR runs (a `types`
//! filter, if any, that holds `reopened`): Jarvis starts CI that did not start by closing and
//! reopening the PR only when one of them would run (`domain::ci_start`).

/// The events that run a workflow on a PR's push.
const PR_EVENTS: [&str; 2] = ["pull_request", "pull_request_target"];

/// The activity type of a push to a PR.
const SYNCHRONIZE: &str = "synchronize";

/// The activity type of a PR reopened.
const REOPENED: &str = "reopened";

/// The workflow files (`name`, `text`) of `files` that run on a push to a PR onto `base`, by
/// file name, in their order; only `.yml` and `.yaml` files count.
#[must_use]
pub(crate) fn ci_on_a_pr_push<'a>(
    files: impl IntoIterator<Item = (&'a str, &'a str)>,
    base: &str,
) -> Vec<String> {
    named_that_run(files, base, SYNCHRONIZE)
}

/// The workflow files of `files` that a reopen of a PR onto `base` runs (issue #152): as
/// [`ci_on_a_pr_push`], with `reopened` in place of `synchronize`.
#[must_use]
pub(crate) fn ci_on_a_reopen<'a>(
    files: impl IntoIterator<Item = (&'a str, &'a str)>,
    base: &str,
) -> Vec<String> {
    named_that_run(files, base, REOPENED)
}

/// The names of the workflow files of `files` that the PR activity `action` onto `base` runs.
fn named_that_run<'a>(
    files: impl IntoIterator<Item = (&'a str, &'a str)>,
    base: &str,
    action: &str,
) -> Vec<String> {
    files
        .into_iter()
        .filter(|(name, _)| {
            std::path::Path::new(name).extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("yml") || ext.eq_ignore_ascii_case("yaml")
            })
        })
        .filter(|(_, text)| runs_on(text, base, action))
        .map(|(name, _)| name.to_owned())
        .collect()
}

/// Whether the workflow `text` runs on a push to a PR onto `base` (see the module's head).
#[cfg(test)]
#[must_use]
pub(crate) fn runs_on_a_pr_push(text: &str, base: &str) -> bool {
    runs_on(text, base, SYNCHRONIZE)
}

/// Whether the workflow `text` runs on the PR activity `action` onto `base`.
fn runs_on(text: &str, base: &str, action: &str) -> bool {
    let lines: Vec<(usize, &str)> = text
        .lines()
        .map(uncommented)
        .filter(|line| !line.trim().is_empty())
        .map(|line| (indent_of(line), line.trim()))
        .collect();
    let Some(at) = lines
        .iter()
        .position(|(indent, line)| *indent == 0 && on_value(line).is_some())
    else {
        return false;
    };
    let value = on_value(lines[at].1).unwrap_or_default();
    if !value.is_empty() {
        return flow_items(value).iter().any(|event| is_pr_event(event));
    }
    let block: Vec<(usize, &str)> = lines[at + 1..]
        .iter()
        .take_while(|(indent, _)| *indent > 0)
        .copied()
        .collect();
    let Some(child) = block.first().map(|(indent, _)| *indent) else {
        return false;
    };
    let mut at = 0;
    while at < block.len() {
        let (indent, line) = block[at];
        let body_end = block[at + 1..]
            .iter()
            .position(|(deeper, _)| *deeper <= child)
            .map_or(block.len(), |end| at + 1 + end);
        if indent == child {
            if let Some(event) = line.strip_prefix('-') {
                if is_pr_event(unquoted(event.trim())) {
                    return true;
                }
            } else if let Some((key, rest)) = line.split_once(':')
                && is_pr_event(unquoted(key.trim()))
                && event_lets_it_through(rest.trim(), &block[at + 1..body_end], base, action)
            {
                return true;
            }
        }
        at = body_end;
    }
    false
}

/// Whether a PR event of an `on:` block, its inline value `inline` and its body `body`, runs on
/// the PR activity `action` onto `base`.
fn event_lets_it_through(inline: &str, body: &[(usize, &str)], base: &str, action: &str) -> bool {
    if !matches!(inline, "" | "null" | "~" | "{}") {
        // A one-line map of filters: read as no CI, as the module's head says.
        return false;
    }
    let Some(level) = body.first().map(|(indent, _)| *indent) else {
        return true;
    };
    let mut filters: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut at = 0;
    while at < body.len() {
        let (indent, line) = body[at];
        let end = body[at + 1..]
            .iter()
            .position(|(deeper, _)| *deeper <= level)
            .map_or(body.len(), |end| at + 1 + end);
        if indent == level
            && let Some((key, rest)) = line.split_once(':')
        {
            let rest = rest.trim();
            let values = if rest.is_empty() {
                body[at + 1..end]
                    .iter()
                    .filter_map(|(_, item)| item.strip_prefix('-'))
                    .map(|item| unquoted(item.trim()))
                    .collect()
            } else {
                flow_items(rest)
            };
            filters.push((unquoted(key.trim()), values));
        }
        at = end;
    }
    filters.iter().all(|(key, values)| match *key {
        "paths" | "paths-ignore" => false,
        "types" => values.contains(&action),
        "branches" => !has_negation(values) && values.iter().any(|glob| matches(glob, base)),
        "branches-ignore" => !values.iter().any(|glob| matches(glob, base)),
        _ => true,
    })
}

/// The value after a top-level `on:` key (`on`, `"on"`, `'on'`, or YAML 1.1's `true`).
fn on_value(line: &str) -> Option<&str> {
    let (key, rest) = line.split_once(':')?;
    matches!(unquoted(key.trim()), "on" | "true").then(|| rest.trim())
}

/// The items of a one-line list (`[a, b]`) or of a scalar (`a`).
fn flow_items(value: &str) -> Vec<&str> {
    let inner = value
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(value);
    inner
        .split(',')
        .map(|item| unquoted(item.trim()))
        .filter(|item| !item.is_empty())
        .collect()
}

fn is_pr_event(event: &str) -> bool {
    PR_EVENTS.contains(&event)
}

fn has_negation(globs: &[&str]) -> bool {
    globs.iter().any(|glob| glob.starts_with('!'))
}

/// `line` without its comment: a `#` at its start or after a space.
fn uncommented(line: &str) -> &str {
    if line.trim_start().starts_with('#') {
        return "";
    }
    line.find(" #").map_or(line, |at| &line[..at])
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn unquoted(text: &str) -> &str {
    text.strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .or_else(|| {
            text.strip_prefix('\'')
                .and_then(|rest| rest.strip_suffix('\''))
        })
        .unwrap_or(text)
}

/// Whether the branch `name` matches GitHub's filter `glob`: `*` any characters but `/`, `**`
/// any characters, `?` one character.
fn matches(glob: &str, name: &str) -> bool {
    fn from(glob: &[u8], name: &[u8]) -> bool {
        match glob {
            [] => name.is_empty(),
            [b'*', b'*', rest @ ..] => (0..=name.len()).any(|at| from(rest, &name[at..])),
            [b'*', rest @ ..] => (0..=name.len())
                .take_while(|at| *at == 0 || name[at - 1] != b'/')
                .any(|at| from(rest, &name[at..])),
            [b'?', rest @ ..] => !name.is_empty() && from(rest, &name[1..]),
            [first, rest @ ..] => name.first() == Some(first) && from(rest, &name[1..]),
        }
    }
    from(glob.as_bytes(), name.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue #152: GitHub's default types hold `reopened`, so a workflow with no `types` runs
    /// on a reopen; one whose `types` leave it out does not.
    #[test]
    fn a_reopen_runs_the_workflows_whose_types_allow_it() {
        let files = [
            ("pr.yml", "on: pull_request\n"),
            (
                "sync.yml",
                "on:\n  pull_request:\n    types: [opened, synchronize]\n",
            ),
            (
                "both.yml",
                "on:\n  pull_request:\n    types: [synchronize, reopened]\n",
            ),
        ];

        assert_eq!(ci_on_a_reopen(files, "main"), ["pr.yml", "both.yml"]);
        assert_eq!(
            ci_on_a_pr_push(files, "main"),
            ["pr.yml", "sync.yml", "both.yml"]
        );
    }

    #[test]
    fn a_scalar_pull_request_runs_on_a_push() {
        assert!(runs_on_a_pr_push(
            "name: ci\non: pull_request\njobs: {}\n",
            "main"
        ));
    }

    #[test]
    fn a_one_line_list_with_pull_request_runs_on_a_push() {
        assert!(runs_on_a_pr_push("on: [push, pull_request]\n", "main"));
    }

    #[test]
    fn a_push_only_workflow_does_not() {
        assert!(!runs_on_a_pr_push(
            "on:\n  push:\n    branches: [main]\n",
            "main"
        ));
    }

    #[test]
    fn a_block_with_synchronize_on_the_base_runs_on_a_push() {
        let text = "name: pr\n\"on\":\n  pull_request:\n    types: [opened, synchronize]\n    \
                    branches:\n      - main\n  workflow_dispatch:\njobs:\n  test:\n    runs-on: x\n";
        assert!(runs_on_a_pr_push(text, "main"));
    }

    #[test]
    fn a_block_list_of_events_runs_on_a_push() {
        assert!(runs_on_a_pr_push(
            "on:\n  - push\n  - pull_request_target\n",
            "main"
        ));
    }

    #[test]
    fn a_types_filter_without_synchronize_does_not() {
        let text = "on:\n  pull_request:\n    types: [labeled]\n";
        assert!(!runs_on_a_pr_push(text, "main"));
    }

    #[test]
    fn a_paths_filter_may_hold_it_back() {
        let text = "on:\n  pull_request:\n    paths:\n      - 'src/**'\n";
        assert!(!runs_on_a_pr_push(text, "main"));
    }

    #[test]
    fn a_branch_filter_reads_the_base() {
        let text = "on:\n  pull_request:\n    branches: ['release/*']\n";
        assert!(runs_on_a_pr_push(text, "release/1.2"));
        assert!(!runs_on_a_pr_push(text, "main"));
    }

    #[test]
    fn branches_ignore_skips_the_base() {
        let text = "on:\n  pull_request:\n    branches-ignore: [main] # not main\n";
        assert!(!runs_on_a_pr_push(text, "main"));
        assert!(runs_on_a_pr_push(text, "dev"));
    }

    #[test]
    fn a_commented_out_trigger_does_not() {
        assert!(!runs_on_a_pr_push(
            "on:\n  # pull_request:\n  push:\n",
            "main"
        ));
    }

    #[test]
    fn only_yaml_files_that_run_on_a_push_are_named() {
        let files = [
            ("pr.yml", "on: pull_request\n"),
            ("release.yaml", "on: push\n"),
            ("README.md", "on: pull_request\n"),
            ("checks.yaml", "on: [pull_request]\n"),
        ];
        assert_eq!(ci_on_a_pr_push(files, "main"), ["pr.yml", "checks.yaml"]);
    }
}
