//! Take over (the Review desk, design §5.8): the user takes a trusted bot's PR over, so a Worker
//! may push to its branch. [`refusal`] is the one rule of which PR may be taken over: the Review
//! card's answer (`review_card::answer_refusal`) and the take itself (Task 18a) both read it, so
//! the rule lives here once.

use super::Item;
use super::review_items::is_trusted_bot;

/// Why a take over of a PR that is not a trusted bot's is refused: a teammate's PR, or a bot's
/// with a commit that is not the bot's, gets no push of Jarvis's.
pub(crate) const TAKE_OVER_REFUSED: &str =
    "take over is only for a trusted bot's PR: Jarvis never pushes to a teammate's PR";

/// Why a take over of a trusted bot's PR is refused until the take over itself is built
/// (Task 18a lifts it): an answer the engine cannot carry out is never stored.
pub(crate) const TAKE_OVER_NOT_YET: &str = "take over is not yet in this version";

/// Why review item `item` may not be taken over now; none when it may. A PR is a trusted bot's
/// only at the head its change facts were read at (`is_trusted_bot`).
#[must_use]
#[expect(
    clippy::unnecessary_wraps,
    reason = "Task 18a's take over returns none for a trusted bot's PR; callers keep that shape"
)]
pub(crate) fn refusal(item: &Item) -> Option<&'static str> {
    let trusted = item
        .requested_review
        .as_ref()
        .is_some_and(|review| is_trusted_bot(review, &review.head));
    if trusted {
        Some(TAKE_OVER_NOT_YET)
    } else {
        Some(TAKE_OVER_REFUSED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot_item() -> Item {
        serde_json::from_str(include_str!(
            "../../../fixtures/samples/item-review-request.json"
        ))
        .unwrap()
    }

    #[test]
    fn a_teammates_pr_is_never_taken_over() {
        let mut item = bot_item();
        let review = item.requested_review.as_mut().unwrap();
        review.author = "teammate-a".to_owned();
        review.author_is_bot = false;

        assert_eq!(refusal(&item), Some(TAKE_OVER_REFUSED));
    }

    #[test]
    fn a_trusted_bots_pr_waits_for_the_take_over_itself() {
        assert_eq!(refusal(&bot_item()), Some(TAKE_OVER_NOT_YET));
    }
}
