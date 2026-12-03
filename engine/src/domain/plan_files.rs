//! The files a plan makes and edits, and the overlap of two plans of one batch (issue #94).
//!
//! The Workers of a batch run at the same time: two plans that change the same file give two
//! PRs that conflict. A plan lists the files it makes and the files it edits, as data, under
//! its `### Files` section ([`FILES`]), one bullet each: `makes: <path>` or `edits: <path>`
//! ([`files_in`], read with `plan_claims::section_bullets`). The planner's rules ask for the
//! section ([`planner_rule`]); the plan reviewer's rules make a missing section a finding
//! ([`reviewer_rule`]).
//!
//! When a plan is ready (its card is asked, `rules::plan_reviewed`), [`overlaps`] compares its
//! files with the files of the other Items of its batch whose plan is ready too: its card is
//! open, or it is approved (the Item runs or is in review). Each Item that changes one of the
//! same files is a [`PlanOverlap`] on the Plan card: "Also changed by #<n>: <file>". An overlap
//! always asks the card, even on a step 5 set to Automatic, so the user knows of it before the
//! second Worker starts. The card offers Run after (an Approve with `runAfter`, which the
//! plan keeps as `WorkPlan::runs_after`), Run at the same time (an Approve) and Change the
//! plan (a Change).
//!
//! An Item that runs after others waits in the dispatch ([`waits_for`], `dispatch::Held::After`)
//! until each of them ended for its batch (`batch_report::outcome_of`: merged, closed, done
//! without a PR, skipped or left blocked) or is gone, its `next` "waits for the PR of #<n> to
//! merge" ([`WAITS_FOR_THE_PR_OF`]). Its own Worker never started, but it is not queued for the
//! batch's end (`batch_report::queued_to_start`): while the first Item is blocked, both are
//! asked the end card, and "Leave it blocked" on the first one lets the second one start. No
//! Item runs after an Item that runs after it: the card leaves such an Item out, and a Run
//! after that would close the circle is asked again ([`RUNS_AFTER_THIS_ONE`]).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::HudState;
use super::batch_report;
use super::dispatch::who;
use super::ids::ItemId;
use super::item::{Class, Item};
use super::plan_claims::section_bullets;

/// The name of a plan's section of files: `### Files` (or `## Files`).
pub(crate) const FILES: &str = "Files";

/// What a plan does to one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileChange {
    /// The plan makes the file: it is new.
    Makes,
    /// The plan edits a file that exists.
    Edits,
}

impl FileChange {
    /// The change's word in a plan: `makes` or `edits`.
    #[must_use]
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Makes => "makes",
            Self::Edits => "edits",
        }
    }
}

/// One file of a plan's [`FILES`] section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlannedFile {
    /// What the plan does to it.
    pub change: FileChange,
    /// Its path from the repository's root, as [`path_of`] reads it.
    pub path: String,
}

/// The files of `plan`'s [`FILES`] section, in its order. A bullet leads with its change
/// (`makes` or `edits`, in any case, bold or in backticks) and `:`, then the path. A bullet
/// with no change (`- None`) or no path is no file.
#[must_use]
pub(crate) fn files_in(plan: &str) -> Vec<PlannedFile> {
    section_bullets(plan, FILES)
        .iter()
        .filter_map(|bullet| {
            let bare = bullet.trim_start_matches(['*', '`', '_']);
            let (lead, rest) = bare.split_once(':')?;
            let word = lead.trim_end_matches(['*', '`', '_']).trim();
            let change = [FileChange::Makes, FileChange::Edits]
                .into_iter()
                .find(|change| word.eq_ignore_ascii_case(change.word()))?;
            Some(PlannedFile {
                change,
                path: path_of(rest)?,
            })
        })
        .collect()
}

/// The path a bullet's text after its change names: its first word, its backticks and a
/// leading `./` dropped, so `` `./src/a.rs` (the filter) `` and `src/a.rs` are one file.
fn path_of(text: &str) -> Option<String> {
    let word = text
        .trim_start_matches(['*', '`', '_'])
        .split_whitespace()
        .next()?
        .trim_matches(['`', '*', ',', ';']);
    let path = word.strip_prefix("./").unwrap_or(word);
    (!path.is_empty()).then(|| path.to_owned())
}

/// The paths `plan` makes or edits.
#[must_use]
pub(crate) fn paths_in(plan: &str) -> BTreeSet<String> {
    files_in(plan).into_iter().map(|file| file.path).collect()
}

/// Another Item of the batch that plans to change a file this plan changes too (issue #94):
/// the Plan card's "Also changed by <name>: <file>".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct PlanOverlap {
    /// The other Item.
    pub item: ItemId,
    /// How the card names it: `#<n>`, or a request's `req-<k>`.
    pub name: String,
    /// Its title.
    pub title: String,
    /// The files both plans change, in path order.
    pub files: Vec<String>,
}

/// The Items of `id`'s batch in `state` whose ready plan changes a file of `plan` (issue #94),
/// in the state's order: each other Item of the same batch (a loose Item has none) that has not
/// ended (not done, not skipped), whose plan waits for no review and no revision (its card is
/// open, or it is approved), and that does not run after `id` itself. None when `plan` lists
/// no file.
#[must_use]
pub(crate) fn overlaps(state: &HudState, id: &ItemId, plan: &str) -> Vec<PlanOverlap> {
    let ours = paths_in(plan);
    let Some(batch) = state.items.get(id).and_then(|item| item.batch.as_ref()) else {
        return Vec::new();
    };
    if ours.is_empty() {
        return Vec::new();
    }
    state
        .items
        .iter()
        .filter(|(other, item)| {
            *other != id
                && item.batch.as_ref() == Some(batch)
                && !matches!(item.class, Class::Done | Class::Skipped)
        })
        .filter_map(|(other, item)| {
            let theirs = item
                .plan
                .as_ref()
                .filter(|plan| plan.reviewing.is_none() && plan.revising.is_none())
                .filter(|plan| !plan.runs_after.contains(id))?;
            let files: Vec<String> = paths_in(&theirs.text)
                .intersection(&ours)
                .cloned()
                .collect();
            (!files.is_empty()).then(|| PlanOverlap {
                item: other.clone(),
                name: who(item),
                title: item.title.clone(),
                files,
            })
        })
        .collect()
}

/// The note of a Run after whose card names an Item that runs after this one now: the card is
/// asked again.
pub(crate) const RUNS_AFTER_THIS_ONE: &str = "an Item on the card runs after this one";

/// The note of a Run after on a card that names no other Item: the card is asked again.
pub(crate) const NOTHING_TO_RUN_AFTER: &str = "the card names no Item to run after";

/// The Items a Run after on a card of `overlaps` makes Item `id` of `state` wait for.
///
/// # Errors
///
/// [`NOTHING_TO_RUN_AFTER`] when the card names none; [`RUNS_AFTER_THIS_ONE`] when one of them
/// runs after `id` (its plan's Run after was taken after this card was asked).
pub(crate) fn run_after(
    state: &HudState,
    id: &ItemId,
    overlaps: &[PlanOverlap],
) -> Result<Vec<ItemId>, &'static str> {
    if overlaps.is_empty() {
        return Err(NOTHING_TO_RUN_AFTER);
    }
    let circle = overlaps.iter().any(|overlap| {
        state
            .items
            .get(&overlap.item)
            .and_then(|item| item.plan.as_ref())
            .is_some_and(|plan| plan.runs_after.contains(id))
    });
    if circle {
        return Err(RUNS_AFTER_THIS_ONE);
    }
    Ok(overlaps
        .iter()
        .map(|overlap| overlap.item.clone())
        .collect())
}

/// The lead of the `next` of an Item that waits for another Item's PR: `waits for the PR of
/// #<n> to merge`.
pub(crate) const WAITS_FOR_THE_PR_OF: &str = "waits for the PR of ";

/// What the end of a [`WAITS_FOR_THE_PR_OF`] line says.
const TO_MERGE: &str = " to merge";

/// The `next` of an Item of `state` that waits for the PR of the first Item its plan runs
/// after that has not ended for its batch (merged, closed, done without a PR, skipped, left
/// blocked) and is not gone; none when it waits for none.
#[must_use]
pub(crate) fn waits_for(state: &HudState, item: &Item) -> Option<String> {
    let plan = item.plan.as_ref()?;
    plan.runs_after.iter().find_map(|first| {
        let first = state.items.get(first)?;
        batch_report::outcome_of(first, false)
            .is_none()
            .then(|| format!("{WAITS_FOR_THE_PR_OF}{}{TO_MERGE}", who(first)))
    })
}

/// Whether `line` is the `next` of an Item that waits for another Item's PR ([`waits_for`]).
#[must_use]
pub(crate) fn is_wait_line(line: &str) -> bool {
    line.starts_with(WAITS_FOR_THE_PR_OF) && line.ends_with(TO_MERGE)
}

/// The planner's rule of files (issue #94): the `### Files` section, each file the plan makes
/// or edits, one bullet each.
#[must_use]
pub(crate) fn planner_rule() -> String {
    format!(
        "- List each file the plan makes and each file it edits, in a section `### {FILES}` \
         under the detail, one bullet each with its path from the repository's root: `- \
         makes: <path>` for a new file, `- edits: <path>` for a file that exists. Jarvis \
         compares the list with the plans of the other Items of the batch, whose Workers run \
         at the same time, and tells the user when two plans change the same file."
    )
}

/// The plan reviewer's rule of files (issue #94): a missing or incomplete section is a finding.
#[must_use]
pub(crate) fn reviewer_rule() -> String {
    format!(
        "- The plan lists each file it makes (`makes: <path>`) and each file it edits (`edits: \
         <path>`) in its `### {FILES}` section. A missing section, or a file the steps change \
         that the section leaves out, is a finding: `revise`."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::examples::item_id;

    /// Issue #94's case: the plan makes a new test file and edits a source file.
    const PLAN: &str = "## Outcome\nThe list filters.\n\n## Detail\n\n### Files\n\
        - makes: `src/list.test.ts`\n\
        - **Edits**: ./src/list.ts (the filter)\n\
        - None\n\n\
        ### Steps\n1. edits: not a file, another section\n";

    /// Each file of the section, with its change and its path; a bullet with no change and a
    /// line of another section are no file.
    #[test]
    fn the_files_section_gives_each_file_and_its_change() {
        assert_eq!(
            files_in(PLAN),
            [
                PlannedFile {
                    change: FileChange::Makes,
                    path: "src/list.test.ts".to_owned()
                },
                PlannedFile {
                    change: FileChange::Edits,
                    path: "src/list.ts".to_owned()
                },
            ]
        );
    }

    /// A plan with no files section changes no file the engine knows of.
    #[test]
    fn a_plan_with_no_files_section_lists_no_file() {
        assert!(paths_in("## Outcome\nA filter.\n").is_empty());
    }

    /// The wait line names the first Item, and reads as one.
    #[test]
    fn the_wait_line_names_the_first_item() {
        let line = format!("{WAITS_FOR_THE_PR_OF}#16{TO_MERGE}");
        assert_eq!(line, "waits for the PR of #16 to merge");
        assert!(is_wait_line(&line));
        assert!(!is_wait_line("waits for your answer"));
    }

    /// A Run after on a card with no overlap is asked again.
    #[test]
    fn a_run_after_with_nothing_to_run_after_is_refused() {
        let state = HudState::default();
        assert_eq!(
            run_after(&state, &item_id("acme-demo-15"), &[]),
            Err(NOTHING_TO_RUN_AFTER)
        );
    }

    /// The planner's rule asks for the section and both changes; the reviewer's refuses a plan
    /// without it.
    #[test]
    fn the_rules_ask_for_the_files_section() {
        let rule = planner_rule();
        for part in ["`### Files`", "`- makes: <path>`", "`- edits: <path>`"] {
            assert!(rule.contains(part), "{part}: {rule}");
        }
        assert!(reviewer_rule().contains("A missing section"));
    }
}
