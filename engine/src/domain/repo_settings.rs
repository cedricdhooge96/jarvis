//! The repository settings: the Workers' lowest and highest model, the floor and the ceiling
//! (spec §8.5). The other values of the eleven moved into the flows' steps in user-flow P4
//! (`flow`: step 2 the rater's model class, effort, access and trust tick; step 12 how a
//! conflict is resolved and what happens to other PRs; step 13 a missing approval; step 14 a
//! cherry-pick PR's merge; `prGate` went: a PR found later always asks a start card, spec §7).
//! This module keeps their words ([`ConflictWay`], [`OtherPrs`], [`MissingApprovals`],
//! [`CherryPickMerge`], [`RaterEffort`], [`RaterAccess`]), which the steps' options use.
//!
//! The layers (§7): [`RepoSettings::defaults`] (the shared `fixtures/repo-settings.json`), then
//! My defaults' floor and ceiling (the newest taken `myDefaults` doc), then the newest taken
//! `repoSettings` inbox doc of the repository (Ruling 3B-P1); [`settings_of`] is the one seam
//! every rule calls.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::ids::{InboxId, RepoName};
use super::inbox::InboxDoc;
#[cfg(test)]
use super::routing;
use super::routing::{Bounds, Effort, LadderStep};

/// How a Worker settles a conflict with the default branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ConflictWay {
    /// Merge the default branch in (never rebase, never force-push).
    Merge,
    /// Rebase on the default branch; Jarvis force-pushes with lease (the agent never pushes).
    Rebase,
}

impl ConflictWay {
    /// The clause the worker prompt's `{conflict}` slot takes: the whole way, in order, from
    /// the first step to the commit (the prompt adds only the `FIXED:` line). The agent never
    /// pushes (P1 Task 8): Jarvis pushes the result, with a lease after a rebase (Task 11).
    #[must_use]
    pub(crate) fn prompt_sentence(self) -> &'static str {
        match self {
            Self::Merge => {
                "merge `origin/<base>` (the base branch the message names; the message says \
                 whether Jarvis fetched it) into your branch (never rebase or force-push), \
                 resolve conflicts so both sides survive, rerun the checks, commit"
            }
            Self::Rebase => {
                "rebase your branch on `origin/<base>` (the base branch the message names; the \
                 message says whether Jarvis fetched it), resolve conflicts so both sides \
                 survive, rerun the checks, commit (Jarvis pushes it with --force-with-lease; you \
                 never push)"
            }
        }
    }
}

/// What the follow does with a PR that is not the Item's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum OtherPrs {
    /// Follow it as any PR.
    Follow,
    /// Merge it when ready, send no fixes.
    MergeOnly,
    /// Show it, touch nothing.
    ShowOnly,
}

/// What a PR that lacks its approvals gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MissingApprovals {
    /// Ask the user.
    Ask,
    /// Wait for the review.
    Wait,
    /// Leave it to GitHub's branch rules.
    GithubRules,
}

/// What a cherry-pick PR's merge needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CherryPickMerge {
    /// Merge it when ready.
    Merge,
    /// Ask the user.
    Ask,
    /// Leave it to the user.
    Never,
}

/// The rater's effort: the four words a rating may run at (spec §3, controller's call 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum RaterEffort {
    Low,
    Medium,
    High,
    Xhigh,
}

impl RaterEffort {
    /// The routing's effort of the same word.
    #[must_use]
    pub fn effort(self) -> Effort {
        match self {
            Self::Low => Effort::Low,
            Self::Medium => Effort::Medium,
            Self::High => Effort::High,
            Self::Xhigh => Effort::Xhigh,
        }
    }

    /// The rater's effort of the routing's `effort`; `max`, which the rater has not, reads
    /// as `xhigh`.
    #[must_use]
    pub fn of_effort(effort: Effort) -> Self {
        match effort {
            Effort::Low => Self::Low,
            Effort::Medium => Self::Medium,
            Effort::High => Self::High,
            Effort::Xhigh | Effort::Max => Self::Xhigh,
        }
    }
}

/// What the rater's call may reach (spec §3, the access ladder).
// Ordered by the ladder, `facts` below `github` below `full` (`raises_a_bound`); a plain comment,
// so the bindings' doc text stays as protocol 5 pinned it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum RaterAccess {
    /// The engine's facts and the clone: `Read`, `Grep`, `Glob`, no `gh` login.
    Facts,
    /// Also the three `gh` reads of an issue and a PR, with the host's login.
    Github,
    /// Also the web and the whole shell; only with `raterAccessTrusted`.
    Full,
}

/// The settings of one repository on the wire: the Workers' floor and ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct RepoSettings {
    /// The lowest ladder step a Worker starts on.
    pub worker_floor: LadderStep,
    /// The highest ladder step a Worker or an Agent runs on without the user's word.
    pub worker_ceiling: LadderStep,
}

impl RepoSettings {
    /// The defaults, as `fixtures/repo-settings.json` holds them (a test reads that file).
    #[must_use]
    pub fn defaults() -> Self {
        Self {
            worker_floor: LadderStep::C1Medium,
            worker_ceiling: LadderStep::C3High,
        }
    }

    /// The Workers' floor and ceiling (spec §8.5). A floor above the ceiling is kept as it is
    /// (the clamp then gives the ceiling); a floor of `c4/high`, which no taken doc holds
    /// (`InboxDoc::validate` refuses it), reads as `c3/high`.
    #[must_use]
    pub fn bounds(&self) -> Bounds {
        Bounds::capped(self.worker_floor, self.worker_ceiling)
    }

    /// These settings with each value `overrides` sets in its place.
    #[must_use]
    fn with(self, overrides: RepoOverrides) -> Self {
        Self {
            worker_floor: overrides.worker_floor.unwrap_or(self.worker_floor),
            worker_ceiling: overrides.worker_ceiling.unwrap_or(self.worker_ceiling),
        }
    }
}

/// The values one layer sets (a `repoSettings` doc, My defaults); `None` is "the layer below".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RepoOverrides {
    pub worker_floor: Option<LadderStep>,
    pub worker_ceiling: Option<LadderStep>,
}

/// My defaults' floor and ceiling: the newest taken `myDefaults` doc's; none without one.
fn my_defaults_overrides(inbox: &BTreeMap<InboxId, InboxDoc>) -> RepoOverrides {
    match super::flow::newest_my_defaults(inbox).map(|(_, doc)| doc) {
        Some(InboxDoc::MyDefaults {
            worker_floor,
            worker_ceiling,
            ..
        }) => RepoOverrides {
            worker_floor: *worker_floor,
            worker_ceiling: *worker_ceiling,
        },
        _ => RepoOverrides::default(),
    }
}

/// The settings of `repo`: [`RepoSettings::defaults`], then My defaults (the newest taken
/// `myDefaults` doc), then the newest taken `repoSettings` doc of `repo` in `inbox` (in the
/// engine's taking order, [`InboxDoc::taking_order`], never by the writer's clock alone: two
/// devices write these docs, W3). The one seam every rule calls.
#[must_use]
pub(crate) fn settings_of(inbox: &BTreeMap<InboxId, InboxDoc>, repo: &RepoName) -> RepoSettings {
    let mine = RepoSettings::defaults().with(my_defaults_overrides(inbox));
    newest_overrides(inbox, repo).map_or(mine, |overrides| mine.with(overrides))
}

/// The floor and the ceiling of the repository `repo` (an Item's `owner/name`) in `inbox`
/// ([`settings_of`]); My defaults' (else the defaults') for a `repo` that is no `owner/name`
/// (no doc can name one).
#[must_use]
pub(crate) fn bounds_of(inbox: &BTreeMap<InboxId, InboxDoc>, repo: &str) -> Bounds {
    RepoName::new(repo).map_or_else(
        |_| {
            RepoSettings::defaults()
                .with(my_defaults_overrides(inbox))
                .bounds()
        },
        |repo| settings_of(inbox, &repo).bounds(),
    )
}

/// `doc`, a paired remote tab's `repoSettings` doc, with each value it leaves out as the
/// repository's newest taken doc in `inbox` has it (the user's ruling of 2026-11-15, U2). A doc
/// is a whole layer over the defaults (A4), so without this a remote change of one value would
/// put the other value the desktop set back to its default. A value `doc` names stays its own
/// ([`raises_a_bound`] refused it when it raises). Any other doc is returned as it is.
#[must_use]
pub fn with_desktop_values(mut doc: InboxDoc, inbox: &BTreeMap<InboxId, InboxDoc>) -> InboxDoc {
    let Some((repo, _)) = doc.repo_overrides() else {
        return doc;
    };
    let desktop = newest_overrides(inbox, &repo).unwrap_or_default();
    if let InboxDoc::RepoSettings {
        worker_floor,
        worker_ceiling,
        ..
    } = &mut doc
    {
        *worker_floor = worker_floor.or(desktop.worker_floor);
        *worker_ceiling = worker_ceiling.or(desktop.worker_ceiling);
    }
    doc
}

/// Why a paired remote tab's `repoSettings` doc is refused when it raises a bound (call 30).
pub const RAISED_AT_THE_DESKTOP: &str =
    "a remote tab may lower the floor, the ceiling and the rater's model, not raise them";

/// Why `doc`, a paired remote tab's `repoSettings` doc, is refused: it names a `workerFloor` or
/// a `workerCeiling` above the repository's current one ([`settings_of`] over `inbox`). A
/// remote tab may lower each and raise none (spec §5, §8.5, call 30): a raised ceiling reaches
/// `c4`, which can bill usage credits without asking, and a raised floor starts every Item
/// higher. "Above" is the ladder's order; the same value is no raise, and a value the doc
/// leaves out is none (the actor carries the desktop's, [`with_desktop_values`]). The rater's
/// model and access are step 2's now (`flow::changes_what_runs` judges a remote raise of them).
/// None for any other doc.
#[must_use]
pub fn raises_a_bound(doc: &InboxDoc, inbox: &BTreeMap<InboxId, InboxDoc>) -> Option<&'static str> {
    let (repo, named) = doc.repo_overrides()?;
    let now = settings_of(inbox, &repo);
    let raised = named
        .worker_floor
        .is_some_and(|floor| floor > now.worker_floor)
        || named
            .worker_ceiling
            .is_some_and(|ceiling| ceiling > now.worker_ceiling);
    raised.then_some(RAISED_AT_THE_DESKTOP)
}

/// The values the newest taken `repoSettings` doc of `repo` sets; none without one.
fn newest_overrides(inbox: &BTreeMap<InboxId, InboxDoc>, repo: &RepoName) -> Option<RepoOverrides> {
    inbox
        .iter()
        .filter(|(_, doc)| doc.done_at().is_some())
        .filter_map(|(id, doc)| {
            let (named, overrides) = doc.repo_overrides()?;
            (named == *repo).then_some((doc.taking_order(id), overrides))
        })
        .max_by_key(|(order, _)| *order)
        .map(|(_, overrides)| overrides)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn inbox(docs: &[(&str, Value)]) -> BTreeMap<InboxId, InboxDoc> {
        docs.iter()
            .map(|(id, doc)| {
                (
                    InboxId::new(*id).unwrap(),
                    serde_json::from_value(doc.clone()).unwrap(),
                )
            })
            .collect()
    }

    /// A taken `repoSettings` doc of `repo` written at `at`, with `values` set.
    fn doc(repo: &str, at: &str, values: &Value) -> Value {
        let mut doc = json!({"kind": "repoSettings", "repo": repo, "at": at,
            "doneAt": "2026-11-07T10:00:00Z", "note": null});
        for (key, value) in values.as_object().unwrap() {
            doc[key] = value.clone();
        }
        doc
    }

    fn demo() -> RepoName {
        RepoName::new("acme/demo").unwrap()
    }

    #[test]
    fn the_defaults_match_the_fixture() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../fixtures/repo-settings.json")).unwrap();
        assert_eq!(
            serde_json::to_value(RepoSettings::defaults()).unwrap(),
            fixture["defaults"]
        );
    }

    /// `LadderStep`'s refusal.
    #[test]
    fn a_step_doc_naming_c3_low_is_refused() {
        for key in ["workerFloor", "workerCeiling"] {
            let refused = serde_json::from_value::<InboxDoc>(doc(
                "acme/demo",
                "2026-11-07T09:00:00Z",
                &json!({ key: "c3/low" }),
            ))
            .unwrap_err();
            assert!(
                refused
                    .to_string()
                    .contains("c3/low is not a step of the ladder"),
                "{refused}"
            );
        }
    }

    /// The floor stops at `c3/high` (spec §8.5).
    #[test]
    fn a_floor_of_c4_high_is_invalid() {
        let floor: InboxDoc = serde_json::from_value(doc(
            "acme/demo",
            "2026-11-07T09:00:00Z",
            &json!({"workerFloor": "c4/high"}),
        ))
        .unwrap();
        assert_eq!(
            floor.validate().map_err(|error| error.to_string()),
            Err("the floor stops at c3/high".to_owned())
        );
    }

    /// A floor above the ceiling is held: the clamp gives the ceiling.
    #[test]
    fn a_floor_above_the_ceiling_clamps_to_the_ceiling() {
        let settings = RepoSettings {
            worker_floor: LadderStep::C3High,
            worker_ceiling: LadderStep::C2High,
        };
        let bounds = settings.bounds();
        let low = LadderStep::C1Medium.tier();
        assert_eq!(routing::clamp(low, &bounds).0, LadderStep::C2High.tier());
    }

    fn remote(values: &Value) -> InboxDoc {
        let mut doc = json!({"kind": "repoSettings", "repo": "acme/demo",
            "at": "2026-11-07T10:00:00Z"});
        for (key, value) in values.as_object().unwrap() {
            doc[key] = value.clone();
        }
        serde_json::from_value(doc).unwrap()
    }

    fn desktop(values: &Value) -> BTreeMap<InboxId, InboxDoc> {
        inbox(&[(
            "1-repo-settings-a",
            doc("acme/demo", "2026-11-07T09:00:00Z", values),
        )])
    }

    /// Call 30: a remote tab lowers a bound, and raises none.
    #[test]
    fn a_remote_doc_raising_the_ceiling_or_the_floor_is_refused() {
        let set = desktop(&json!({"workerFloor": "c2/medium", "workerCeiling": "c2/high"}));
        for lowered in [
            json!({"workerCeiling": "c1/medium"}),
            json!({"workerFloor": "c1/medium"}),
            json!({"workerFloor": "c2/medium", "workerCeiling": "c2/high"}),
        ] {
            assert_eq!(raises_a_bound(&remote(&lowered), &set), None, "{lowered}");
        }
        for raised in [
            json!({"workerCeiling": "c3/medium"}),
            json!({"workerCeiling": "c4/high"}),
            json!({"workerFloor": "c2/high"}),
            json!({"workerFloor": "c1/medium", "workerCeiling": "c3/high"}),
        ] {
            assert_eq!(
                raises_a_bound(&remote(&raised), &set),
                Some(RAISED_AT_THE_DESKTOP),
                "{raised}"
            );
        }
    }

    /// U2: a remote doc keeps the desktop's value of the bound it leaves out.
    #[test]
    fn a_remote_doc_keeps_the_desktops_value_of_every_key_it_leaves_out() {
        let set = desktop(&json!({"workerFloor": "c2/medium", "workerCeiling": "c2/high"}));
        let carried = with_desktop_values(remote(&json!({"workerCeiling": "c2/medium"})), &set);
        let (_, overrides) = carried.repo_overrides().unwrap();
        assert_eq!(overrides.worker_floor, Some(LadderStep::C2Medium));
        assert_eq!(overrides.worker_ceiling, Some(LadderStep::C2Medium));
    }

    #[test]
    fn the_newest_taken_doc_of_a_repository_wins_and_an_untaken_one_does_not_count() {
        let mut untaken = doc(
            "acme/demo",
            "2026-11-07T11:00:00Z",
            &json!({"workerFloor": "c3/high"}),
        );
        untaken["doneAt"] = Value::Null;
        let docs = inbox(&[
            (
                "1-repo-settings-a",
                doc(
                    "acme/demo",
                    "2026-11-07T09:00:00Z",
                    &json!({"workerFloor": "c2/medium"}),
                ),
            ),
            ("2-repo-settings-b", untaken),
            (
                "3-repo-settings-c",
                doc(
                    "acme/api",
                    "2026-11-07T09:30:00Z",
                    &json!({"workerFloor": "c3/medium"}),
                ),
            ),
        ]);
        assert_eq!(
            settings_of(&docs, &demo()).worker_floor,
            LadderStep::C2Medium
        );
        assert_eq!(
            settings_of(&BTreeMap::new(), &demo()),
            RepoSettings::defaults()
        );
    }

    /// User-flow P4: My defaults' lowest and highest model bound every repository, under its
    /// own `repoSettings` doc.
    #[test]
    fn my_defaults_models_bound_every_repository() {
        let my_defaults = json!({"kind": "myDefaults", "workerFloor": "c2/medium",
            "workerCeiling": "c2/high", "at": "2026-11-07T08:00:00Z",
            "doneAt": "2026-11-07T08:00:00Z", "note": null});
        let docs = inbox(&[
            ("0-my-defaults-a", my_defaults.clone()),
            (
                "1-repo-settings-a",
                doc(
                    "acme/demo",
                    "2026-11-07T09:00:00Z",
                    &json!({"workerCeiling": "c3/high"}),
                ),
            ),
        ]);
        let api = settings_of(&docs, &RepoName::new("acme/api").unwrap());
        assert_eq!(
            (api.worker_floor, api.worker_ceiling),
            (LadderStep::C2Medium, LadderStep::C2High)
        );
        let demo = settings_of(&docs, &demo());
        assert_eq!(
            (demo.worker_floor, demo.worker_ceiling),
            (LadderStep::C2Medium, LadderStep::C3High)
        );
        assert_eq!(
            bounds_of(&docs, "acme/tool"),
            RepoSettings {
                worker_floor: LadderStep::C2Medium,
                worker_ceiling: LadderStep::C2High
            }
            .bounds()
        );
    }

    #[test]
    fn each_way_has_its_sentence() {
        assert!(
            ConflictWay::Merge
                .prompt_sentence()
                .contains("merge `origin/<base>`")
        );
        let rebase = ConflictWay::Rebase.prompt_sentence();
        assert!(rebase.contains("rebase your branch on `origin/<base>`"));
        assert!(rebase.contains("--force-with-lease"));
        assert!(
            ConflictWay::Merge
                .prompt_sentence()
                .contains("never rebase")
        );
    }

    #[test]
    fn each_rater_effort_is_the_routings_effort_of_its_word() {
        for (effort, word) in [
            (RaterEffort::Low, Effort::Low),
            (RaterEffort::Medium, Effort::Medium),
            (RaterEffort::High, Effort::High),
            (RaterEffort::Xhigh, Effort::Xhigh),
        ] {
            assert_eq!(effort.effort(), word);
        }
    }
}
