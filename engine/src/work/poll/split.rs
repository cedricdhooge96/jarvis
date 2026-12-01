//! The split's work on the poll (issue #37, `domain::split`): the user's part of a blocked
//! Item read ([`PollWork::ReadYourPart`](super::PollWork::ReadYourPart): its issue's comments,
//! its body as the board last read it), and a split card's Yes written
//! ([`PollWork::Split`](super::PollWork::Split)): the sub-issue opened in the parent's
//! repository, assigned to the user in the same write; linked as a sub-issue of the parent; with
//! a card of the parent on this batch's board, added to that project, given the parent card's
//! iteration and, with Board words, the board's Todo Status. Each write goes through the
//! client's guard: under the write guard each answers "held", and the next write runs with a
//! stand-in id (nothing is sent). It decides nothing: the lines are the domain's.

use super::{Poll, card_of, patiently, writes};
use crate::domain::split::{self, SplitOrder, SplitStep, SplitWrites};
use crate::domain::{CallKind, IssueKey, ItemId, Opened, WorkOutcome, WriteOutcome};
use crate::github::{
    Carded, Viewer, add_issue_to_project, add_sub_issue, card_iteration, create_assigned_issue,
    issue_comments, move_status, repo_check, viewer_id,
};

/// The id a write after one the guard held names: nothing is sent under the guard.
const HELD_ID: &str = "held-by-the-write-guard";

impl Poll {
    /// The token's user (`ViewerId`), read once per Run.
    ///
    /// # Errors
    ///
    /// Why it did not read.
    pub(super) async fn viewer(&mut self) -> Result<Viewer, String> {
        if let Some(viewer) = self.viewer.clone() {
            return Ok(viewer);
        }
        let viewer = patiently(&self.github, None, || {
            viewer_id(&self.github, CallKind::UserRead)
        })
        .await?;
        self.viewer = Some(viewer.clone());
        Ok(viewer)
    }

    /// Reads the user's part of the blocked Item `item` (its issue `key`): its comments, and its
    /// body as the board last read it (`split::your_part`).
    pub(super) async fn read_your_part(&self, item: ItemId, key: &IssueKey) -> WorkOutcome {
        let body = self
            .issues
            .get(key)
            .and_then(Option::as_ref)
            .map(|issue| issue.body.clone())
            .unwrap_or_default();
        let part = patiently(&self.github, None, || {
            issue_comments(&self.github, &key.repo, key.number, CallKind::UserRead)
        })
        .await
        .map(|comments| split::your_part(&body, &comments, &self.me));
        if let Err(reason) = &part {
            tracing::warn!(%item, reason, "the issue's comments did not read");
        }
        WorkOutcome::YourPartRead { item, part }
    }

    /// Writes the split `order` (see the module head): each write's result, in order; the
    /// writes stop at the first that leaves nothing for the next to name (no sub-issue, no
    /// card).
    pub(super) async fn split(&mut self, order: SplitOrder) -> WorkOutcome {
        let mut writes = SplitWrites::default();
        let child = match self.open_part(&order).await {
            Ok(Opened::Sent { id, number }) => {
                writes.steps.push(SplitStep::Opened(Ok(Opened::Sent {
                    id: id.clone(),
                    number,
                })));
                id
            }
            Ok(Opened::Guarded) => {
                writes.steps.push(SplitStep::Opened(Ok(Opened::Guarded)));
                HELD_ID.to_owned()
            }
            Err(reason) => {
                tracing::warn!(item = %order.item, reason, "the sub-issue was not opened");
                writes.steps.push(SplitStep::Opened(Err(reason)));
                return WorkOutcome::Split { order, writes };
            }
        };
        writes.steps.push(SplitStep::Linked(
            self.link_part(&order.parent, &child).await,
        ));
        self.card_part(&order.parent, &child, &mut writes).await;
        for step in &writes.steps {
            if let SplitStep::Linked(Err(reason))
            | SplitStep::Added(Err(reason))
            | SplitStep::Iteration(Err(reason))
            | SplitStep::Status(_, Err(reason)) = step
            {
                tracing::warn!(item = %order.item, reason, "a write of the split was refused");
            }
        }
        WorkOutcome::Split { order, writes }
    }

    /// Opens the sub-issue of `order` in its parent's repository, assigned to the user: the
    /// repository read first (`RepoCheck`, a read), which must have issues on and a permission
    /// for the token, and the token's user.
    async fn open_part(&mut self, order: &SplitOrder) -> Result<Opened, String> {
        let repo = &order.parent.repo;
        let repo = patiently(&self.github, None, || {
            repo_check(&self.github, repo, CallKind::UserRead)
        })
        .await?
        .filter(|found| found.readable && found.issues)
        .ok_or_else(|| format!("{repo} cannot open an issue for this token"))?;
        let viewer = self.viewer().await?;
        let assignees = [viewer.id.as_str()];
        patiently(&self.github, None, || {
            create_assigned_issue(
                &self.github,
                &repo.id,
                (&order.title, &order.body),
                &assignees,
            )
        })
        .await
    }

    /// Links the issue node `child` as a sub-issue of `parent` (its node id read first).
    async fn link_part(&self, parent: &IssueKey, child: &str) -> Result<WriteOutcome, String> {
        let nodes = writes::nodes_of(&self.github, std::slice::from_ref(parent)).await;
        let parent = writes::node_of(&nodes, parent)?;
        patiently(&self.github, None, || {
            add_sub_issue(&self.github, &parent.id, child)
        })
        .await
    }

    /// The sub-issue `child`'s card: added to the project of `parent`'s card on this batch's
    /// board, given that card's iteration and, with Board words, the board's Todo Status; with
    /// no such card, a line that says so.
    async fn card_part(&self, parent: &IssueKey, child: &str, writes: &mut SplitWrites) {
        let (Some(board), Ok(parent_card)) =
            (self.board.clone(), card_of(&self.items, parent, true))
        else {
            writes
                .steps
                .push(SplitStep::NotSent(split::NO_CARD.to_owned()));
            return;
        };
        let added = patiently(&self.github, None, || {
            add_issue_to_project(&self.github, &board.project_id, child)
        })
        .await;
        let card = match added {
            Ok(Carded::Sent(card)) => {
                writes.steps.push(SplitStep::Added(Ok(WriteOutcome::Sent)));
                card
            }
            Ok(Carded::Guarded) => {
                writes
                    .steps
                    .push(SplitStep::Added(Ok(WriteOutcome::Guarded)));
                HELD_ID.to_owned()
            }
            Err(reason) => {
                writes.steps.push(SplitStep::Added(Err(reason)));
                return;
            }
        };
        let iteration = patiently(&self.github, None, || {
            card_iteration(&self.github, &parent_card, CallKind::UserRead)
        })
        .await;
        match iteration {
            Ok(Some(iteration)) => {
                let set = patiently(&self.github, None, || {
                    crate::github::set_iteration(&self.github, &board.project_id, &card, &iteration)
                })
                .await;
                writes.steps.push(SplitStep::Iteration(set));
            }
            Ok(None) => {}
            Err(reason) => writes.steps.push(SplitStep::Iteration(Err(reason))),
        }
        if !self.setup(&parent.repo).moves_cards() {
            writes
                .steps
                .push(SplitStep::NotSent(split::NO_BOARD_WORDS.to_owned()));
            return;
        }
        let Some((word, option)) = split::todo_option(board.options.keys())
            .and_then(|word| Some((word.clone(), board.options.get(word)?.clone())))
        else {
            writes
                .steps
                .push(SplitStep::NotSent(split::NO_TODO.to_owned()));
            return;
        };
        let moved = patiently(&self.github, None, || {
            move_status(
                &self.github,
                &board.project_id,
                &card,
                &board.status_field_id,
                &option,
            )
        })
        .await
        .map(|moved| match moved {
            crate::github::MoveOutcome::Moved => WriteOutcome::Sent,
            crate::github::MoveOutcome::Guarded => WriteOutcome::Guarded,
        });
        writes.steps.push(SplitStep::Status(word, moved));
    }
}
