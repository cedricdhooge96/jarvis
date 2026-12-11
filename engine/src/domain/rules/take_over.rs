//! The take over's Worker start (the Review desk, Task 18a; `domain::take_over`): at the read of
//! the PR the take over asked, the Worker starts on the bot's branch as a message's Worker
//! starts on a PR's branch (`answers::start_on_branch`), on the Implement step's model. A start
//! that cannot go now (no free place, the write guard) is held as an escalation's is
//! (`commands::restart`): the write guard's "would start" line, else the item `blocked` with
//! why. Its Worker still waits for a read then: the next read, or a `retry`'s
//! (`take_over::again`), starts it at the same pinned head.

use std::collections::BTreeMap;

use super::super::answers::start_on_branch;
use super::super::commands::restart;
use super::super::flow::{self, plan_rule_for};
use super::super::flow_step::BuiltInStep;
use super::super::pr_facts::PrFacts;
use super::super::repo_settings::bounds_of;
use super::super::routing::Route;
use super::super::take_over;
use super::super::{HudState, InboxDoc, InboxId, ItemId};
use super::{Work, WorkContext};

/// `next` with review item `id`'s take over carried out at the read `facts` of its PR, and the
/// work it hands out; `next` as it was when no take over waits for this read.
pub(super) fn at_read(
    mut next: HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    facts: &PrFacts,
    ctx: &WorkContext<'_>,
) -> (HudState, Vec<Work>) {
    let now = ctx.wake.now;
    let Some(item) = next.items.get(id) else {
        return (next, Vec::new());
    };
    let model = flow::of_item(&next, inbox, item)
        .settings(BuiltInStep::Implement)
        .and_then(|settings| settings.model.clone());
    let bounds = bounds_of(inbox, &item.repo);
    let Some(item) = next.items.get_mut(id) else {
        return (next, Vec::new());
    };
    let Some(kind) = take_over::at_read(item, facts, now) else {
        return (next, Vec::new());
    };
    // Task 18c's Issue step goes here, before the Worker: its creation option decides it.
    let cell = take_over::implement_cell(model.as_ref(), &bounds);
    // The route stands for the rating a review item never had: the fill runs on its cell, and
    // an escalation of this Worker steps up from it (`worker::routes_committed`).
    // A later start (an escalation, a retry) keeps the route its first start made: its count
    // and its pending step are what bound the paid sessions and step the cell up.
    let route = item
        .route
        .get_or_insert_with(|| Route::of_step(cell, &bounds));
    item.tier = Some(route.current());
    match start_on_branch(&next, inbox, id, kind.clone(), ctx) {
        Ok((mut started, work)) => {
            if let Some(item) = started.items.get_mut(id) {
                take_over::started(item);
            }
            (started, work.into_iter().collect())
        }
        Err(held) => {
            let when = plan_rule_for(&next, inbox, id);
            let work = next
                .items
                .get_mut(id)
                .and_then(|item| restart(id, item, kind, Some(held), inbox, now, when));
            (next, work.into_iter().collect())
        }
    }
}
