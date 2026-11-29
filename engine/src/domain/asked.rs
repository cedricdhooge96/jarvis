//! Question ids: `<item id>-<k>`, or `<batch id>-<k>` for a batch's start card (`run-<k>` for
//! the batch a store of schema 7 held), never reused. A Question that is deleted (a start card
//! replaced, an Item gone) may still be named by an answer doc, so its id must not come back
//! for another Question; the workspace remembers the highest `<k>` of each prefix
//! (`workspace.questionIds`).

use std::collections::BTreeMap;

use super::HudState;
use super::ids::{InboxId, QuestionId};
use super::inbox::InboxDoc;
use super::question::Question;
use super::workspace::Workspace;

/// The next Question id of `prefix`: `<prefix>-<k>`, `<k>` one above the highest of that
/// prefix in `workspace.questionIds`, in the `live` Questions and in every Question id an inbox
/// doc names. It raises `workspace.questionIds`, so the next call gives the one after.
pub(crate) fn next_question_id(
    prefix: &str,
    run: &mut Workspace,
    live: &BTreeMap<QuestionId, Question>,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> QuestionId {
    let named = inbox.values().filter_map(InboxDoc::question);
    let highest = live
        .keys()
        .chain(named)
        .filter_map(|id| id.number_of(prefix))
        .chain(run.question_ids.get(prefix).copied())
        .max()
        .unwrap_or(0);
    let k = highest.saturating_add(1);
    run.question_ids.insert(prefix.to_owned(), k);
    QuestionId::numbered(prefix, k)
}

/// `question` asked in `next` under the next id of `prefix` (`live`: the Questions before the
/// commit, see [`next_question_id`]). Always some since the workspace is always on (user-flow
/// P3); its callers still read an id that a state with no Run could not give.
#[expect(
    clippy::unnecessary_wraps,
    reason = "its callers take an optional id; P3's later tasks ask without a batch too"
)]
pub(super) fn ask(
    next: &mut HudState,
    live: &BTreeMap<QuestionId, Question>,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    prefix: &str,
    question: Question,
) -> Option<QuestionId> {
    let id = next_question_id(prefix, &mut next.workspace, live, inbox);
    next.questions.insert(id.clone(), question);
    Some(id)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::next_question_id;
    use crate::domain::{InboxDoc, InboxId, Question, QuestionId, Workspace};

    fn run() -> Workspace {
        Workspace::default()
    }

    fn question() -> Question {
        serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-choice.json"
        ))
        .unwrap()
    }

    fn live(ids: &[&str]) -> BTreeMap<QuestionId, Question> {
        ids.iter()
            .map(|id| (QuestionId::new(*id).unwrap(), question()))
            .collect()
    }

    fn answer(question: &str) -> InboxDoc {
        serde_json::from_value(json!({
            "kind": "answer", "question": question, "questionAskedAt": "2026-10-28T09:00:00Z",
            "answer": "Yes", "attachments": [], "at": "2026-10-28T09:05:00Z",
            "doneAt": null, "note": null
        }))
        .unwrap()
    }

    #[test]
    fn the_first_id_of_a_prefix_is_1_and_each_next_one_is_one_above() {
        let mut run = run();
        let none = BTreeMap::new();
        let first = next_question_id("acme-demo-13", &mut run, &none, &BTreeMap::new());
        let second = next_question_id("acme-demo-13", &mut run, &none, &BTreeMap::new());
        let gate = next_question_id("run", &mut run, &none, &BTreeMap::new());
        assert_eq!(
            [first.as_str(), second.as_str(), gate.as_str()],
            ["acme-demo-13-1", "acme-demo-13-2", "run-1"]
        );
        assert_eq!(
            run.question_ids,
            BTreeMap::from([("acme-demo-13".to_owned(), 2), ("run".to_owned(), 1)])
        );
    }

    #[test]
    fn the_live_questions_and_the_inbox_count_and_other_prefixes_do_not() {
        let mut run = run();
        let live = live(&["acme-demo-13-2", "acme-demo-130-9", "acme-demo-13-x"]);
        let inbox = BTreeMap::from([(
            InboxId::new("1-answer-a").unwrap(),
            answer("acme-demo-13-5"),
        )]);
        let id = next_question_id("acme-demo-13", &mut run, &live, &inbox);
        assert_eq!(id.as_str(), "acme-demo-13-6");
        let other = next_question_id("acme-demo-1", &mut run, &live, &inbox);
        assert_eq!(
            other.as_str(),
            "acme-demo-1-1",
            "acme-demo-13-… is not acme-demo-1's"
        );
    }

    #[test]
    fn a_question_id_is_never_reused_after_its_question_was_deleted() {
        let mut run = run();
        let mut questions = BTreeMap::new();
        let gate = next_question_id("run", &mut run, &questions, &BTreeMap::new());
        questions.insert(gate.clone(), question());
        questions.remove(&gate);
        let again = next_question_id("run", &mut run, &questions, &BTreeMap::new());
        assert_eq!((gate.as_str(), again.as_str()), ("run-1", "run-2"));
    }
}
