//! Parked Items (spec §3, "Parked Items"; issue #14): an Item whose Question the user answered
//! with "I need to clarify" (an `answer` doc with `clarify: true`) waits for the user.
//!
//! Derived from the state and the inbox at each use, never stored. A parked Item keeps its
//! Class and its Questions; it gets no rating, no On Hold move and no Worker, and the plan
//! marks it, until a later answer to one of its Questions or a `message` for it.
//!
//! Unparking rates nothing by itself: no work follows the reply that unparks. An Item that
//! waited unrated is rated at the next change the poll sees on the board, or in the next
//! Run; one whose text changed while it was parked keeps the rating it had until its text
//! changes again (the poll reads it then) or a new Run reads every rated text again.

use std::collections::{BTreeMap, BTreeSet};

use super::HudState;
use super::answers::answers;
use super::ids::{InboxId, ItemId, Timestamp};
use super::inbox::InboxDoc;

/// The Items the user parked: those whose newest reply is a clarify answer. An Item's replies
/// are the answer docs to its Questions in `state`, each matched to its Question as it was
/// asked (`answers::answers`), and the `message` docs for it; the newest is the one with the
/// later `at`, the later id on a tie.
#[must_use]
pub(crate) fn parked(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> BTreeSet<ItemId> {
    let mut newest: BTreeMap<&ItemId, (&Timestamp, &InboxId, bool)> = BTreeMap::new();
    for (id, doc) in inbox {
        let Some((item, clarify)) = reply_of(state, doc) else {
            continue;
        };
        if !state.items.contains_key(item) {
            continue;
        }
        let reply = (doc.at(), id, clarify);
        newest
            .entry(item)
            .and_modify(|was| {
                if (reply.0, reply.1) > (was.0, was.1) {
                    *was = reply;
                }
            })
            .or_insert(reply);
    }
    newest
        .into_iter()
        .filter(|(_, (_, _, clarify))| *clarify)
        .map(|(item, _)| item.clone())
        .collect()
}

/// The Item `doc` replies about, and whether it is a clarify answer: an answer to one of the
/// Item's Questions as it was asked, or a `message` for it; `None` for any other doc.
fn reply_of<'a>(state: &'a HudState, doc: &'a InboxDoc) -> Option<(&'a ItemId, bool)> {
    match doc {
        InboxDoc::Message { item, .. } => Some((item, false)),
        InboxDoc::Answer {
            question, clarify, ..
        } => {
            let asked = state
                .questions
                .get(question)
                .filter(|asked| answers(doc, question, asked))?;
            // A card of fixed options refuses a clarify (Ruling R10 of P4): it parks nothing.
            if *clarify && super::answers::is_fixed_card(state, question, asked) {
                return None;
            }
            Some((asked.item()?, *clarify))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use serde_json::{Value, json};

    use super::parked;
    use crate::domain::carry::examples::{item, question, rated, state};
    use crate::domain::examples::item_id;
    use crate::domain::{HudState, InboxDoc, InboxId, ItemId};

    /// When the Questions of these examples were asked.
    const ASKED: &str = "2026-10-28T09:30:00Z";

    /// Item 101, rated, with two rating Questions (`-1`, `-2`); Item 7, rated, with one (`-1`).
    fn rated_items() -> HudState {
        let rated_item = |n| {
            rated(
                item("acme/demo", n, "todo"),
                "sonnet/high",
                "standard",
                Some("h"),
            )
        };
        state(
            vec![
                ("acme-demo-101", rated_item(101)),
                ("acme-demo-7", rated_item(7)),
            ],
            vec![
                ("acme-demo-101-1", question(Some("acme-demo-101"))),
                ("acme-demo-101-2", question(Some("acme-demo-101"))),
                ("acme-demo-7-1", question(Some("acme-demo-7"))),
            ],
        )
    }

    fn doc(value: Value) -> InboxDoc {
        serde_json::from_value(value).unwrap()
    }

    /// An answer to `question` as it was asked, written at `at`.
    fn answer(question: &str, at: &str, text: &str, clarify: bool) -> InboxDoc {
        answered_at(question, ASKED, at, text, clarify)
    }

    fn answered_at(question: &str, asked: &str, at: &str, text: &str, clarify: bool) -> InboxDoc {
        doc(json!({
            "kind": "answer", "question": question, "questionAskedAt": asked,
            "answer": text, "clarify": clarify, "attachments": [], "at": at,
            "doneAt": at, "note": null
        }))
    }

    fn message(item: &str, at: &str) -> InboxDoc {
        doc(json!({
            "kind": "message", "item": item, "text": "Here is what I meant.",
            "attachments": [], "at": at, "doneAt": null, "note": null
        }))
    }

    fn inbox(docs: Vec<(&str, InboxDoc)>) -> BTreeMap<InboxId, InboxDoc> {
        docs.into_iter()
            .map(|(id, doc)| (InboxId::new(id).unwrap(), doc))
            .collect()
    }

    fn ids(items: &[&str]) -> BTreeSet<ItemId> {
        items.iter().map(|item| item_id(item)).collect()
    }

    #[test]
    fn a_clarify_answer_parks_its_item() {
        let state = rated_items();
        let clarified = inbox(vec![(
            "1793000000000-answer-a1",
            answer("acme-demo-101-1", "2026-10-28T09:40:00Z", "", true),
        )]);
        assert_eq!(parked(&state, &clarified), ids(&["acme-demo-101"]));
        // With an answer text too, and the other Item's answers change nothing of it.
        let with_text = inbox(vec![
            (
                "1793000000000-answer-a1",
                answer(
                    "acme-demo-101-2",
                    "2026-10-28T09:40:00Z",
                    "which table?",
                    true,
                ),
            ),
            (
                "1793000000001-answer-a2",
                answer(
                    "acme-demo-7-1",
                    "2026-10-28T09:41:00Z",
                    "In the table footer",
                    false,
                ),
            ),
        ]);
        assert_eq!(parked(&state, &with_text), ids(&["acme-demo-101"]));
        // A plain answer parks nothing.
        let plain = inbox(vec![(
            "1793000000000-answer-a1",
            answer(
                "acme-demo-101-1",
                "2026-10-28T09:40:00Z",
                "In the table footer",
                false,
            ),
        )]);
        assert_eq!(parked(&state, &plain), BTreeSet::new());
    }

    #[test]
    fn a_clarify_answer_to_a_question_not_as_asked_parks_nothing() {
        let mut state = rated_items();
        let clarify_old = inbox(vec![(
            "1793000000000-answer-a1",
            answered_at(
                "acme-demo-101-1",
                "2026-10-28T09:00:00Z",
                "2026-10-28T09:40:00Z",
                "",
                true,
            ),
        )]);
        assert_eq!(
            parked(&state, &clarify_old),
            BTreeSet::new(),
            "another askedAt"
        );
        let clarify_gone = inbox(vec![(
            "1793000000000-answer-a1",
            answer("acme-demo-101-9", "2026-10-28T09:40:00Z", "", true),
        )]);
        assert_eq!(
            parked(&state, &clarify_gone),
            BTreeSet::new(),
            "no such Question"
        );
        // A Question whose Item left the state parks nothing either.
        state.items.shift_remove(&item_id("acme-demo-101"));
        let clarified = inbox(vec![(
            "1793000000000-answer-a1",
            answer("acme-demo-101-1", "2026-10-28T09:40:00Z", "", true),
        )]);
        assert_eq!(
            parked(&state, &clarified),
            BTreeSet::new(),
            "the Item is gone"
        );
    }

    #[test]
    fn a_later_answer_or_message_unparks_it() {
        let state = rated_items();
        let clarify = (
            "1793000000000-answer-a1",
            answer("acme-demo-101-1", "2026-10-28T09:40:00Z", "", true),
        );
        // A later answer to the same Question, or to another Question of the Item.
        for question in ["acme-demo-101-1", "acme-demo-101-2"] {
            let answered = inbox(vec![
                clarify.clone(),
                (
                    "1793000000001-answer-a2",
                    answer(
                        question,
                        "2026-10-28T09:45:00Z",
                        "In the table footer",
                        false,
                    ),
                ),
            ]);
            assert_eq!(parked(&state, &answered), BTreeSet::new(), "{question}");
        }
        // A later message for the Item.
        let messaged = inbox(vec![
            clarify.clone(),
            (
                "1793000000001-message-a2",
                message("acme-demo-101", "2026-10-28T09:45:00Z"),
            ),
        ]);
        assert_eq!(parked(&state, &messaged), BTreeSet::new());
        // An earlier answer or message leaves it parked; so does a later one for another Item.
        let earlier = inbox(vec![
            clarify.clone(),
            (
                "1792000000000-answer-a0",
                answer(
                    "acme-demo-101-2",
                    "2026-10-28T09:35:00Z",
                    "In the table footer",
                    false,
                ),
            ),
            (
                "1792000000001-message-a0",
                message("acme-demo-101", "2026-10-28T09:36:00Z"),
            ),
            (
                "1793000000002-message-a3",
                message("acme-demo-7", "2026-10-28T09:50:00Z"),
            ),
        ]);
        assert_eq!(parked(&state, &earlier), ids(&["acme-demo-101"]));
        // A later clarify parks it again; on the same `at`, the later id is the newer.
        let again = inbox(vec![
            clarify,
            (
                "1793000000001-answer-a2",
                answer("acme-demo-101-2", "2026-10-28T09:45:00Z", "Above", false),
            ),
            (
                "1793000000002-answer-a3",
                answer("acme-demo-101-2", "2026-10-28T09:45:00Z", "", true),
            ),
        ]);
        assert_eq!(parked(&state, &again), ids(&["acme-demo-101"]));
    }
}
