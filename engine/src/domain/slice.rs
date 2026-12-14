//! The part of the inbox a snapshot carries.

use std::collections::{BTreeMap, BTreeSet};

use super::HudState;
use super::ids::{BatchId, InboxId, QuestionId};
use super::inbox::{InboxDoc, newest_of_each_repository};
use super::issue_draft::in_draft;
use super::repo_setup::newest_setup_docs;

/// The docs a snapshot sends, since the full inbox keeps every doc ever written:
/// the undone ones; those of a current question or a current Item; every rejected
/// request and every taken `addWork` doc with a note (each stays visible until the user
/// dismisses it: board 4.1's "No access"); every request in the issue draft (D12: pending
/// while the draft call runs, its card waits, or its issue's create runs); each taken
/// `issueDraft` doc whose draft card is open
/// (a refused create's note, D12); the newest `repoSettings` doc of
/// each repository (Plan 3B, U14); the newest taken `repoSetup` doc of each repository (the one
/// its Setup reads); the newest taken `batchSettings` doc of each batch (its note); the newest
/// `newBatch` doc (a refused one's note is what the HUD shows),
/// each `newBatch` doc that made a batch the workspace holds, the newest `settings` doc, and
/// (user-flow P4) the newest taken `flows` doc of each repository and the newest taken
/// `myDefaults` doc: the layers `flow::flow_of` reads. "Newest" is the engine's taking order ([`InboxDoc::taking_order`]:
/// an untaken doc, else the later `doneAt`, then `at`, then id), so the snapshot carries the
/// doc the rules apply whatever its writer's clock (W3).
#[must_use]
pub(crate) fn inbox_slice(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> BTreeMap<InboxId, InboxDoc> {
    let newest_start = newest(inbox, |doc| matches!(doc, InboxDoc::NewBatch { .. }));
    // The doc that made a batch the workspace holds stays beside a newer refused one.
    let made_a_batch = |doc: &InboxDoc| {
        matches!(doc, InboxDoc::NewBatch { batch: Some(batch), .. }
            if state.workspace.batches.contains_key(batch))
    };
    let newest_settings = newest(inbox, |doc| matches!(doc, InboxDoc::Settings { .. }));
    // The newest `repoSettings` doc of each repository, taken or not: the HUD shows what it
    // wrote last.
    let newest_repo_settings: BTreeSet<&InboxId> = newest_of_each_repository(inbox.iter(), |doc| {
        doc.repo_overrides().map(|(repo, _)| repo)
    })
    .into_values()
    .collect();
    let taken_repo_setups: BTreeSet<&InboxId> = newest_setup_docs(inbox).into_values().collect();
    let newest_batch_settings = newest_batch_settings(inbox);
    let taken_flows: BTreeSet<&InboxId> = newest_of_each_repository(
        inbox.iter().filter(|(_, doc)| doc.done_at().is_some()),
        |doc| match doc {
            InboxDoc::Flows { repo, .. } => super::ids::RepoName::new(repo.as_str()).ok(),
            _ => None,
        },
    )
    .into_values()
    .collect();
    let my_defaults = super::flow::newest_my_defaults(inbox).map(|(id, _)| id);
    inbox
        .iter()
        .filter(|(id, doc)| {
            doc.done_at().is_none()
                || doc
                    .question()
                    .is_some_and(|question| state.questions.contains_key(question))
                || doc
                    .item()
                    .is_some_and(|item| state.items.contains_key(item))
                || doc.is_rejected_request()
                || doc.is_noted_add_work()
                || in_draft(id, doc)
                || draft_open(state, doc)
                || newest_start == Some(*id)
                || made_a_batch(doc)
                || newest_settings == Some(*id)
                || newest_repo_settings.contains(id)
                || taken_repo_setups.contains(id)
                || newest_batch_settings.contains(id)
                || taken_flows.contains(id)
                || my_defaults == Some(*id)
        })
        .map(|(id, doc)| (id.clone(), doc.clone()))
        .collect()
}

/// Whether `doc` is an `issueDraft` doc of a request whose draft card is open (D12): a refused
/// create's note is what the card shows.
fn draft_open(state: &HudState, doc: &InboxDoc) -> bool {
    matches!(doc, InboxDoc::IssueDraft { request, done_at: Some(_), .. }
        if state.questions.contains_key(&QuestionId::of_draft(request)))
}

/// The newest taken `batchSettings` doc of each batch (P3 Task 6, Task 16 I4): a refused
/// change's note is what the HUD shows beside the batch.
fn newest_batch_settings(inbox: &BTreeMap<InboxId, InboxDoc>) -> BTreeSet<&InboxId> {
    let mut newest: BTreeMap<&BatchId, &InboxId> = BTreeMap::new();
    for (id, doc) in inbox {
        let InboxDoc::BatchSettings {
            batch,
            done_at: Some(_),
            ..
        } = doc
        else {
            continue;
        };
        let newer = newest
            .get(batch)
            .is_none_or(|was| doc.taking_order(id) > inbox[*was].taking_order(was));
        if newer {
            newest.insert(batch, id);
        }
    }
    newest.into_values().collect()
}

fn newest(
    inbox: &BTreeMap<InboxId, InboxDoc>,
    of_kind: impl Fn(&InboxDoc) -> bool,
) -> Option<&InboxId> {
    inbox
        .iter()
        .filter(|(_, doc)| of_kind(doc))
        .max_by_key(|(id, doc)| doc.taking_order(id))
        .map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::inbox_slice;
    use crate::domain::HudState;
    use crate::domain::ids::InboxId;
    use crate::domain::inbox::InboxDoc;
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    const AT: &str = "2026-10-28T09:45:00Z";
    const DONE: &str = "2026-10-28T09:50:00Z";

    fn state() -> HudState {
        let mut item: Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/item.json")).unwrap();
        item["title"] = json!("Add the export button");
        let question: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-choice.json"
        ))
        .unwrap();
        serde_json::from_value(json!({
            "items": {"acme-demo-101": item},
            "questions": {"acme-demo-101-1": question}
        }))
        .unwrap()
    }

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

    fn ids(slice: &BTreeMap<InboxId, InboxDoc>) -> Vec<&str> {
        slice.keys().map(InboxId::as_str).collect()
    }

    fn answer(question: &str, done: Option<&str>) -> Value {
        json!({"kind": "answer", "question": question, "questionAskedAt": AT, "answer": "yes", "attachments": [],
            "at": AT, "doneAt": done, "note": null})
    }

    fn settings(at: &str, done: Option<&str>) -> Value {
        json!({"kind": "settings", "at": at, "doneAt": done, "note": null})
    }

    fn start(at: &str) -> Value {
        json!({"kind": "newBatch", "source": {"type": "epic", "ref": "acme/demo#100"}, "name": null,
            "agentsAtOnce": 2, "newItems": "ask",
            "at": at, "doneAt": DONE, "note": null})
    }

    /// Review desk Task 11: a taken answer to an open Review card stays beside its card, so the
    /// HUD shows it answered; once the card goes, so does the answer.
    #[test]
    fn keeps_a_taken_review_answer_while_its_card_is_open() {
        let mut state = state();
        let card = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-review.json"
        ))
        .unwrap();
        let mut answer: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/inbox-review-answer.json"
        ))
        .unwrap();
        answer["doneAt"] = json!(DONE);
        let inbox = inbox(&[("1-reviewAnswer-a", answer)]);
        assert!(inbox_slice(&state, &inbox).is_empty(), "no card, no answer");

        let id = crate::domain::ids::QuestionId::new("review-acme-api-482-3f1c9a526f1e").unwrap();
        state.questions.insert(id, card);

        assert_eq!(ids(&inbox_slice(&state, &inbox)), ["1-reviewAnswer-a"]);
    }

    #[test]
    fn keeps_undone() {
        let inbox = inbox(&[("1-answer-a", answer("gone-1", None))]);
        assert_eq!(ids(&inbox_slice(&state(), &inbox)), ["1-answer-a"]);
    }

    #[test]
    fn keeps_rejected_request() {
        let rejected = json!({"kind": "request", "type": "text", "repo": null, "text": "x", "attachments": [],
            "at": AT, "doneAt": DONE, "note": "no repository"});
        let inbox = inbox(&[("1-request-a", rejected)]);
        assert_eq!(ids(&inbox_slice(&state(), &inbox)), ["1-request-a"]);
    }

    /// D12: a request in the issue draft stays while its call runs, before its card is asked.
    #[test]
    fn keeps_a_request_in_the_draft() {
        let drafting = json!({"kind": "request", "type": "text", "repo": "acme/demo", "text": "x",
            "attachments": [], "question": "1-request-a-draft", "at": AT, "doneAt": DONE,
            "note": null});
        let inbox = inbox(&[("1-request-a", drafting)]);
        assert_eq!(ids(&inbox_slice(&state(), &inbox)), ["1-request-a"]);
    }

    /// Board 4.1's FAILS: a taken `addWork` doc with a note stays until dismissed; one with
    /// no note goes.
    #[test]
    fn keeps_a_noted_add_work_doc() {
        let doc = |note: Option<&str>| {
            json!({"kind": "addWork", "refs": ["acme/x#5"], "hold": false, "at": AT,
                "doneAt": DONE, "note": note})
        };
        let inbox = inbox(&[
            (
                "1-addWork-a",
                doc(Some("No access: acme/x#5 is not readable with this token")),
            ),
            ("2-addWork-b", doc(None)),
        ]);
        assert_eq!(ids(&inbox_slice(&state(), &inbox)), ["1-addWork-a"]);
        assert!(inbox.values().next().unwrap().may_withdraw());
        assert!(!inbox.values().nth(1).unwrap().may_withdraw());
    }

    /// D12: a taken `issueDraft` doc stays while its draft card is open (a refused create's
    /// note), and goes with the card.
    #[test]
    fn keeps_an_issue_draft_doc_while_its_card_is_open() {
        let doc = json!({"kind": "issueDraft", "request": "1-request-r", "title": "T", "body": "B",
            "doneWhen": [], "create": true, "at": AT, "doneAt": DONE, "note": "refused"});
        let inbox = inbox(&[("2-issueDraft-d", doc)]);
        assert!(inbox_slice(&state(), &inbox).is_empty());
        let mut asked = state();
        asked.questions.insert(
            crate::domain::QuestionId::new("1-request-r-draft").unwrap(),
            serde_json::from_value(
                json!({"kind": "draft", "item": null, "request": "1-request-r",
                "repo": "acme/demo", "title": "T", "body": "B", "doneWhen": [], "askedAt": DONE}),
            )
            .unwrap(),
        );
        assert_eq!(ids(&inbox_slice(&asked, &inbox)), ["2-issueDraft-d"]);
    }

    #[test]
    fn keeps_answer_of_current_question() {
        let inbox = inbox(&[("1-answer-a", answer("acme-demo-101-1", Some(DONE)))]);
        assert_eq!(ids(&inbox_slice(&state(), &inbox)), ["1-answer-a"]);
    }

    #[test]
    fn drops_answer_of_removed_question() {
        let inbox = inbox(&[("1-answer-a", answer("acme-demo-101-9", Some(DONE)))]);
        assert!(inbox_slice(&state(), &inbox).is_empty());
    }

    #[test]
    fn keeps_doc_of_current_item_and_drops_doc_of_removed_item() {
        let command = |item: &str| json!({"kind": "command", "type": "retry", "item": item, "at": AT, "doneAt": DONE, "note": null});
        let inbox = inbox(&[
            ("1-command-a", command("acme-demo-101")),
            ("2-command-b", command("acme-demo-999")),
        ]);
        assert_eq!(ids(&inbox_slice(&state(), &inbox)), ["1-command-a"]);
    }

    #[test]
    fn keeps_newest_start_and_settings_only() {
        let inbox = inbox(&[
            ("1-start-a", start("2026-10-28T09:20:00Z")),
            ("3-start-b", start("2026-10-28T09:25:00Z")),
            ("2-settings-a", settings("2026-10-28T09:30:00Z", Some(DONE))),
            ("4-settings-b", settings("2026-10-28T09:40:00Z", Some(DONE))),
        ]);
        assert_eq!(
            ids(&inbox_slice(&state(), &inbox)),
            ["3-start-b", "4-settings-b"]
        );
    }

    fn repo_settings(repo: &str, at: &str) -> Value {
        json!({"kind": "repoSettings", "repo": repo, "otherPRs": "showOnly", "at": at,
            "doneAt": DONE, "note": null})
    }

    #[test]
    fn the_slice_keeps_the_newest_doc_of_each_repository() {
        let inbox = inbox(&[
            (
                "1-repo-settings-a",
                repo_settings("acme/demo", "2026-10-28T09:30:00Z"),
            ),
            (
                "2-repo-settings-b",
                repo_settings("Acme/Demo", "2026-10-28T09:40:00Z"),
            ),
            (
                "3-repo-settings-c",
                repo_settings("acme/api", "2026-10-28T09:20:00Z"),
            ),
            ("4-settings-a", settings("2026-10-28T09:50:00Z", Some(DONE))),
        ]);
        assert_eq!(
            ids(&inbox_slice(&state(), &inbox)),
            ["2-repo-settings-b", "3-repo-settings-c", "4-settings-a"]
        );
    }

    fn repo_setup(repo: &str, at: &str, done: Option<&str>) -> Value {
        json!({"kind": "repoSetup", "repo": repo, "rows": {"mergeAsk": false}, "at": at,
            "doneAt": done, "note": null})
    }

    /// The Setup reads the newest taken `repoSetup` doc of a repository: the slice keeps it
    /// while a newer one waits to be taken, and drops the older taken ones.
    #[test]
    fn the_slice_keeps_the_newest_taken_setup_doc_of_each_repository() {
        let inbox = inbox(&[
            (
                "1-repoSetup-a",
                repo_setup("acme/demo", "2026-10-28T09:30:00Z", Some(DONE)),
            ),
            (
                "2-repoSetup-b",
                repo_setup("acme/demo", "2026-10-28T09:40:00Z", Some(DONE)),
            ),
            (
                "3-repoSetup-c",
                repo_setup("acme/demo", "2026-10-28T09:55:00Z", None),
            ),
            (
                "4-repoSetup-d",
                repo_setup("acme/api", "2026-10-28T09:20:00Z", Some(DONE)),
            ),
        ]);
        assert_eq!(
            ids(&inbox_slice(&state(), &inbox)),
            ["2-repoSetup-b", "3-repoSetup-c", "4-repoSetup-d"]
        );
    }

    /// W3: "newest" is the engine's taking order (`doneAt`, its own clock), not the writer's
    /// `at`: a device whose clock runs behind writes after another's doc was taken, and the
    /// snapshot carries its doc, the one the engine applies.
    #[test]
    fn newest_is_the_doc_taken_last_whatever_its_writers_clock() {
        let repo = |at: &str, done: &str| {
            json!({"kind": "repoSettings", "repo": "acme/demo", "otherPRs": "showOnly",
                "at": at, "doneAt": done, "note": null})
        };
        let inbox = inbox(&[
            (
                "1-settings-a",
                settings("2026-10-28T09:31:00Z", Some("2026-10-28T09:30:00.100Z")),
            ),
            (
                "2-settings-b",
                settings("2026-10-28T09:30:00Z", Some("2026-10-28T09:30:05Z")),
            ),
            (
                "3-repo-settings-a",
                repo("2026-10-28T09:31:00Z", "2026-10-28T09:30:00.100Z"),
            ),
            (
                "4-repo-settings-b",
                repo("2026-10-28T09:30:00Z", "2026-10-28T09:30:05Z"),
            ),
        ]);
        assert_eq!(
            ids(&inbox_slice(&state(), &inbox)),
            ["2-settings-b", "4-repo-settings-b"]
        );
    }

    /// A refused `newBatch` doc (taken with a note) is the newest the HUD shows, with its
    /// note; the doc that made the live batch stays too.
    #[test]
    fn a_refused_new_batch_doc_keeps_the_one_that_made_the_batch() {
        let mut made = start("2026-10-28T09:20:00Z");
        made["batch"] = json!("b1");
        let mut refused = start("2026-10-28T09:40:00Z");
        refused["doneAt"] = json!("2026-10-28T09:55:00Z");
        refused["note"] = json!("a batch is open: one batch at a time for now");
        let mut state = state();
        let batch: crate::domain::Batch =
            serde_json::from_str(include_str!("../../../fixtures/samples/batch.json")).unwrap();
        state.workspace.batches.insert(
            crate::domain::BatchId::new("b1").unwrap(),
            crate::domain::Batch {
                id: crate::domain::BatchId::new("b1").unwrap(),
                ..batch
            },
        );
        let inbox = inbox(&[
            ("1-start-a", made),
            ("2-start-b", refused),
            ("3-start-c", start("2026-10-28T09:30:00Z")),
        ]);
        assert_eq!(
            ids(&inbox_slice(&state, &inbox)),
            ["1-start-a", "2-start-b"]
        );
    }

    #[test]
    fn newest_is_decided_by_the_instant_then_the_id() {
        let inbox = inbox(&[
            (
                "1-settings-a",
                settings("2026-10-28T09:30:00.500Z", Some(DONE)),
            ),
            ("2-settings-b", settings("2026-10-28T09:30:00Z", Some(DONE))),
            ("3-start-a", start(AT)),
            ("4-start-b", start(AT)),
        ]);
        assert_eq!(
            ids(&inbox_slice(&state(), &inbox)),
            ["1-settings-a", "4-start-b"]
        );
    }

    fn batch_settings(batch: &str, done: &str, note: Option<&str>) -> Value {
        json!({"kind": "batchSettings", "batch": batch, "agentsAtOnce": 3, "newItems": null,
            "close": false, "at": AT, "doneAt": done, "note": note})
    }

    /// P3 Task 6 (Task 16 I4): the newest taken `batchSettings` doc of each batch stays, so a
    /// refused change's note reaches the HUD.
    #[test]
    fn keeps_the_newest_taken_batch_settings_of_each_batch() {
        let inbox = inbox(&[
            (
                "1-batch-settings-a",
                batch_settings("b1", "2026-10-28T09:50:00Z", None),
            ),
            (
                "2-batch-settings-b",
                batch_settings(
                    "b1",
                    "2026-10-28T09:51:00Z",
                    Some("no open batch has this id"),
                ),
            ),
            (
                "3-batch-settings-c",
                batch_settings("b2", "2026-10-28T09:50:00Z", None),
            ),
        ]);
        assert_eq!(
            ids(&inbox_slice(&state(), &inbox)),
            ["2-batch-settings-b", "3-batch-settings-c"]
        );
    }
}
