//! The name of an Item's own branch (issue #89): the branch its Worker commits on and the
//! publish pushes, the PR's head branch.
//!
//! A repository's Setup may set a branch name pattern (`branchPattern`, such as
//! `{type}/{issue}-{slug}`): `{type}` is the conventional type of the Item's flow
//! (`publish::conventional_type`: `feat`, `fix`, `chore`), `{issue}` the Item's number, `{slug}`
//! a short form of its title ([`slug`]). Every pattern names `{issue}`, so a filled name is the
//! Item's alone ([`pattern_refusal`]). The name is filled once, at the commit of the Item's
//! first start ([`name_first_starts`]), and kept as `Item.branch` (engine-only): a later change
//! of the title or of the pattern never moves a branch in flight. Jarvis then makes the
//! Worker's worktree on that branch before the Worker starts (`work::plan_base::make_worktree`),
//! and the worker prompt names it, so the Worker makes no branch of its own.
//!
//! Without a pattern the Item keeps no name, and its own branch is `worktree-<Worker name>`,
//! the branch `claude --worktree <name>` makes (`publish::own_branch`).

use std::collections::BTreeMap;

use super::HudState;
use super::ids::{FlowId, InboxId, ItemId};
use super::inbox::InboxDoc;
use super::item::{Item, ItemNumber};
use super::publish::conventional_type;
use super::rating::is_branch_name;
use super::repo_setup::setup_of;

/// The placeholders a pattern may hold.
const PLACEHOLDERS: [&str; 3] = ["{type}", "{issue}", "{slug}"];

/// The most characters of a title's [`slug`].
const SLUG_MAX: usize = 40;

/// Why `pattern` is no branch name pattern: it names a placeholder other than `{type}`,
/// `{issue}` and `{slug}`, it does not name `{issue}`, or a name it fills is no branch name.
/// None when it is one.
#[must_use]
pub fn pattern_refusal(pattern: &str) -> Option<String> {
    let mut rest = pattern;
    while let Some(open) = rest.find('{') {
        let tail = &rest[open..];
        let Some(placeholder) = PLACEHOLDERS.iter().find(|word| tail.starts_with(**word)) else {
            let close = tail.find('}').map_or(tail.len(), |at| at + 1);
            return Some(format!(
                "names {}: use {{type}}, {{issue}} or {{slug}}",
                &tail[..close]
            ));
        };
        rest = &tail[placeholder.len()..];
    }
    if !pattern.contains("{issue}") {
        return Some("does not name {issue}".to_owned());
    }
    let sample = fill(pattern, "feat", &ItemNumber::Int(1), "A title");
    sample
        .is_none()
        .then(|| format!("makes no branch name: {pattern}"))
}

/// `pattern` filled for an Item of number `n`, title `title` and conventional type `kind`, the
/// end trimmed of `-`, `_` and `/` (an empty slug leaves `feat/17`, not `feat/17-`); none when
/// the result is no branch name.
#[must_use]
pub fn fill(pattern: &str, kind: &str, n: &ItemNumber, title: &str) -> Option<String> {
    let filled = pattern
        .replace("{type}", kind)
        .replace("{issue}", &n.to_string())
        .replace("{slug}", &slug(title));
    let name = filled.trim_end_matches(['-', '_', '/']);
    is_branch_name(name).then(|| name.to_owned())
}

/// A short form of `title` for a branch name: its ASCII letters and digits in lower case, each
/// run of other characters one `-`, at most [`SLUG_MAX`] characters, cut at a `-`.
#[must_use]
pub fn slug(title: &str) -> String {
    let words: Vec<String> = title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut slug = String::new();
    for word in words {
        let more = usize::from(!slug.is_empty()) + word.len();
        if slug.len() + more > SLUG_MAX {
            if slug.is_empty() {
                slug = word.chars().take(SLUG_MAX).collect();
            }
            break;
        }
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(&word);
    }
    slug
}

/// The name the Setup's pattern gives `item` on its flow `flow`; none without a pattern, for a
/// cherry-pick's Worker (its own `worktree-<name>-cherry-pick` branch), or when the name is no
/// branch name.
#[must_use]
pub(crate) fn named(pattern: Option<&str>, item: &Item, flow: &FlowId) -> Option<String> {
    if item.cherry_pick_of.is_some() {
        return None;
    }
    fill(pattern?, conventional_type(flow), &item.n, &item.title)
}

/// Each Item of `ids` in `after` that took its copy of the flow in this commit (its first start,
/// `flow::freeze_first_starts`) and has no branch name yet takes the one its repository's
/// Setup's pattern gives it ([`named`]).
pub(crate) fn name_first_starts(
    inbox: &BTreeMap<InboxId, InboxDoc>,
    after: &mut HudState,
    ids: &[ItemId],
) {
    let names: Vec<(ItemId, String)> = ids
        .iter()
        .filter_map(|id| {
            let item = after.items.get(id)?;
            let flow = item.flow_run.as_ref()?;
            if item.branch.is_some() {
                return None;
            }
            let setup = setup_of(after, inbox, &item.repo);
            let name = named(setup.branch_pattern.value.as_deref(), item, &flow.id)?;
            Some((id.clone(), name))
        })
        .collect();
    for (id, name) in names {
        if let Some(item) = after.items.get_mut(&id) {
            item.branch = Some(name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{fill, pattern_refusal, slug};
    use crate::domain::item::ItemNumber;

    const PATTERN: &str = "{type}/{issue}-{slug}";

    #[test]
    fn a_pattern_fills_the_type_the_issue_and_the_slug() {
        assert_eq!(
            fill(
                PATTERN,
                "fix",
                &ItemNumber::Int(17),
                "Sort the list: by date!"
            )
            .as_deref(),
            Some("fix/17-sort-the-list-by-date")
        );
        assert_eq!(
            fill(
                "gh-{issue}",
                "feat",
                &ItemNumber::Text("req-3".to_owned()),
                "x"
            )
            .as_deref(),
            Some("gh-req-3")
        );
    }

    #[test]
    fn an_empty_slug_leaves_no_trailing_dash() {
        assert_eq!(
            fill(PATTERN, "feat", &ItemNumber::Int(17), "Ünïcode ?").as_deref(),
            Some("feat/17-n-code")
        );
        assert_eq!(
            fill(PATTERN, "feat", &ItemNumber::Int(17), "???").as_deref(),
            Some("feat/17")
        );
    }

    #[test]
    fn a_slug_is_short_and_cut_at_a_word() {
        let long = slug("Make the settings page load the repository list faster on a cold start");
        assert_eq!(long, "make-the-settings-page-load-the");
        assert!(long.len() <= 40);
        assert_eq!(slug(&"a".repeat(60)).len(), 40);
    }

    #[test]
    fn a_pattern_names_the_issue_and_only_known_placeholders() {
        assert_eq!(pattern_refusal(PATTERN), None);
        assert_eq!(pattern_refusal("jarvis/{issue}"), None);
        assert_eq!(
            pattern_refusal("{type}/{slug}").as_deref(),
            Some("does not name {issue}")
        );
        assert_eq!(
            pattern_refusal("{kind}/{issue}").as_deref(),
            Some("names {kind}: use {type}, {issue} or {slug}")
        );
        assert_eq!(
            pattern_refusal("-{issue}").as_deref(),
            Some("makes no branch name: -{issue}")
        );
        assert_eq!(
            pattern_refusal("a..b/{issue}").as_deref(),
            Some("makes no branch name: a..b/{issue}")
        );
    }
}
