//! An epic's unfinished work (issue #42): what an issue's sub-issues and the task list of its
//! body leave open, as the board read gives them. Jarvis moves an issue's card to the review
//! word and closes it only when nothing of it is unfinished: an Item whose issue has open
//! sub-issues or unchecked tasks keeps its card where it is at its PR's open, and its PR says
//! `Part of #<n>`, not `Closes #<n>`, so GitHub leaves the issue open at the merge
//! (`publish::IssueLink`); an umbrella waits for its tasks before its close (`umbrella`). The
//! moves and the close are I/O; this module only reads and words.

use serde::{Deserialize, Serialize};

use super::board::SubIssuesSummary;

/// What an issue's sub-issues and task list leave open: none of [`Unfinished::of`] when
/// nothing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unfinished {
    /// Its open sub-issues.
    pub open_sub_issues: u32,
    /// All its sub-issues.
    pub sub_issues: u32,
    /// Its body's unchecked tasks.
    pub open_tasks: u32,
}

impl Unfinished {
    /// What the issue whose sub-issues read `summary` and whose body is `body` leaves open;
    /// none when every sub-issue is closed and every task checked.
    #[must_use]
    pub(crate) fn of(summary: SubIssuesSummary, body: &str) -> Option<Self> {
        let unfinished = Self {
            open_sub_issues: summary.total.saturating_sub(summary.completed),
            sub_issues: summary.total,
            open_tasks: open_tasks(body),
        };
        (unfinished.open_sub_issues > 0 || unfinished.open_tasks > 0).then_some(unfinished)
    }

    /// What is open, in words: "2 of 5 sub-issues and 1 task open", "2 of 5 sub-issues open",
    /// "3 tasks open".
    #[must_use]
    pub(crate) fn words(&self) -> String {
        let sub_issues = (self.open_sub_issues > 0).then(|| {
            format!(
                "{} of {} sub-issue{}",
                self.open_sub_issues,
                self.sub_issues,
                plural(self.sub_issues)
            )
        });
        let tasks = (self.open_tasks > 0)
            .then(|| format!("{} task{}", self.open_tasks, plural(self.open_tasks)));
        let open = match (sub_issues, tasks) {
            (Some(sub_issues), Some(tasks)) => format!("{sub_issues} and {tasks}"),
            (Some(one), None) | (None, Some(one)) => one,
            (None, None) => "nothing".to_owned(),
        };
        format!("{open} open")
    }
}

/// The line of a card kept at `word` at its PR's open while its issue's `unfinished` work is
/// open: "stays at <word>: <what is open>".
#[must_use]
pub(crate) fn stays_line(word: &str, unfinished: &Unfinished) -> String {
    format!("stays at {word}: {}", unfinished.words())
}

/// The tasks of `body` (Markdown) left unchecked: each line whose first words are a list
/// marker (`-`, `*`, `+` or `1.`) and `[ ]`, outside a code fence (` ``` ` or `~~~`).
#[must_use]
pub(crate) fn open_tasks(body: &str) -> u32 {
    let mut fence: Option<&str> = None;
    let mut open = 0u32;
    for line in body.lines() {
        let line = line.trim_start();
        if let Some(marker) = ["```", "~~~"]
            .into_iter()
            .find(|marker| line.starts_with(marker))
        {
            fence = match fence {
                Some(open_marker) if open_marker == marker => None,
                Some(open_marker) => Some(open_marker),
                None => Some(marker),
            };
            continue;
        }
        if fence.is_none() && is_open_task(line) {
            open = open.saturating_add(1);
        }
    }
    open
}

/// Whether `line` (its indent trimmed) is an unchecked task: a list marker, then `[ ]`.
fn is_open_task(line: &str) -> bool {
    let rest = if let Some(rest) = line.strip_prefix(['-', '*', '+']) {
        rest
    } else {
        let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        match line.get(digits..) {
            Some(rest) if digits > 0 => match rest.strip_prefix(['.', ')']) {
                Some(rest) => rest,
                None => return false,
            },
            _ => return false,
        }
    };
    rest.starts_with([' ', '\t']) && rest.trim_start().starts_with("[ ]")
}

fn plural(n: u32) -> &'static str {
    if n == 1 { "" } else { "s" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(total: u32, completed: u32) -> SubIssuesSummary {
        SubIssuesSummary { total, completed }
    }

    #[test]
    fn an_unchecked_task_of_each_list_marker_is_open() {
        let body = "Plan\n- [ ] docs\n* [ ] api\n+ [ ] ui\n1. [ ] cli\n  - [ ] nested\n";
        assert_eq!(open_tasks(body), 5);
    }

    #[test]
    fn a_checked_task_and_a_plain_line_are_not_open() {
        let body = "- [x] done\n- [X] done too\n- a bullet\n[ ] no marker\n-[ ] no space\n";
        assert_eq!(open_tasks(body), 0);
    }

    #[test]
    fn a_task_in_a_code_fence_is_not_open() {
        let body = "```md\n- [ ] an example\n~~~\n- [ ] still the example\n```\n- [ ] real\n";
        assert_eq!(open_tasks(body), 1);
    }

    #[test]
    fn an_issue_with_nothing_open_has_nothing_unfinished() {
        assert_eq!(Unfinished::of(summary(3, 3), "- [x] docs"), None);
        assert_eq!(Unfinished::of(summary(0, 0), ""), None);
    }

    #[test]
    fn open_sub_issues_and_tasks_are_unfinished() {
        assert_eq!(
            Unfinished::of(summary(5, 3), "- [ ] docs"),
            Some(Unfinished {
                open_sub_issues: 2,
                sub_issues: 5,
                open_tasks: 1,
            })
        );
    }

    #[test]
    fn the_words_name_what_is_open() {
        let words = |total, completed, body| {
            Unfinished::of(summary(total, completed), body)
                .unwrap()
                .words()
        };
        assert_eq!(
            words(5, 3, "- [ ] docs"),
            "2 of 5 sub-issues and 1 task open"
        );
        assert_eq!(words(1, 0, ""), "1 of 1 sub-issue open");
        assert_eq!(words(0, 0, "- [ ] a\n- [ ] b\n- [ ] c"), "3 tasks open");
    }

    #[test]
    fn the_stays_line_names_the_word_and_what_is_open() {
        let unfinished = Unfinished::of(summary(5, 3), "- [ ] docs").unwrap();
        assert_eq!(
            stays_line("In Progress", &unfinished),
            "stays at In Progress: 2 of 5 sub-issues and 1 task open"
        );
    }
}
