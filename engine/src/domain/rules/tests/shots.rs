//! Issue #131: a PR's screenshots. The Worker names each PNG of its worktree's shots folder
//! with a `shot:` marker; the PR opens with no `shot:` link, the engine pushes the files to
//! `assets/pr-<n>` once the PR has its number, and edits the PR to the images. A marker whose
//! file did not upload stays a plain line.

use super::pr_reads::{open_case, round_sent};
use super::*;
use crate::domain::probe::PrKey;
use crate::domain::publish::{PrOpening, PushOutcome};
use crate::domain::shots::ShotsOutcome;

const ITEM: &str = "acme-demo-15";
const SHA: &str = "3f9a2c1";
const BRANCH: &str = "worktree-gh-15";

const TEXT: &str = "Title: Sort the list\n\nIt sorts by name.\n\n## Screenshots\n\n![Before](shot:before.png) ![After](shot:after.png)";

fn ended(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, text: &str) -> Patch {
    apply_at(state, inbox, &polled(ended_row(), text, None)).unwrap()
}

/// acme-demo-15 after its push landed, its PR text naming two screenshots: the open.
fn opening() -> (HudState, BTreeMap<InboxId, InboxDoc>, Patch) {
    let (state, inbox) = running();
    let state = ended(&state, &inbox, &format!("{TEXT}\nREADY: {SHA}"))
        .state
        .unwrap();
    let pushed = result(
        START,
        WorkOutcome::Pushed {
            item: item_id(ITEM),
            outcome: PushOutcome::Pushed {
                branch: BRANCH.to_owned(),
                head: "3f9a2c1d4e5f60718293a4b5c6d7e8f901234567".to_owned(),
                committed_on: None,
                template: None,
            },
        },
    );
    let patch = apply_at(&state, &inbox, &pushed).unwrap();
    (patch.state.clone().unwrap(), inbox, patch)
}

fn opened(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
    let outcome = result(
        START,
        WorkOutcome::PrOpened {
            item: item_id(ITEM),
            branch: BRANCH.to_owned(),
            opened: Ok(PrOpening::Created {
                number: 40,
                url: "https://github.com/acme/demo/pull/40".to_owned(),
            }),
            reviewers: None,
            ai: None,
            moved: None,
            assigned: None,
            project: None,
        },
    );
    apply_at(state, inbox, &outcome).unwrap()
}

fn key(number: u32) -> PrKey {
    PrKey {
        repo: RepoName::new("acme/demo").unwrap(),
        number,
        item: item_id(ITEM),
    }
}

fn shots_pushed(body: &str, outcome: ShotsOutcome) -> WorkResult {
    result(
        START,
        WorkOutcome::ShotsPushed {
            item: item_id(ITEM),
            key: key(40),
            head: BRANCH.to_owned(),
            title: "Sort the list".to_owned(),
            body: body.to_owned(),
            outcome,
        },
    )
}

#[test]
fn the_pr_opens_with_no_shot_link() {
    let (_, _, patch) = opening();
    let body = patch
        .work
        .iter()
        .find_map(|work| match work {
            Work::OpenPr { body, .. } => Some(body.clone()),
            _ => None,
        })
        .expect("the open");
    assert!(!body.contains("shot:"), "{body}");
    assert!(
        body.contains("_Before: screenshot `before.png` not uploaded_"),
        "{body}"
    );
}

#[test]
fn the_opened_pr_pushes_its_screenshots_with_the_markers_as_written() {
    let (state, inbox, _) = opening();
    let patch = opened(&state, &inbox);
    let push = patch.work.iter().find_map(|work| match work {
        Work::PushShots {
            key, head, body, ..
        } => Some((key.number, head.as_str(), body.as_str())),
        _ => None,
    });
    let (number, head, body) = push.expect("the screenshots' push");
    assert_eq!((number, head), (40, BRANCH));
    assert!(body.contains("![After](shot:after.png)"), "{body}");
}

#[test]
fn a_pr_text_with_no_marker_pushes_no_screenshot() {
    let (state, inbox) = running();
    let state = ended(
        &state,
        &inbox,
        &format!("Title: Sort the list\n\nIt sorts.\nREADY: {SHA}"),
    )
    .state
    .unwrap();
    let pushed = result(
        START,
        WorkOutcome::Pushed {
            item: item_id(ITEM),
            outcome: PushOutcome::Pushed {
                branch: BRANCH.to_owned(),
                head: "3f9a2c1d4e5f60718293a4b5c6d7e8f901234567".to_owned(),
                committed_on: None,
                template: None,
            },
        },
    );
    let state = apply_at(&state, &inbox, &pushed).unwrap().state.unwrap();
    let patch = opened(&state, &inbox);
    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::PushShots { .. })),
        "{:?}",
        patch.work
    );
}

#[test]
fn pushed_screenshots_edit_the_pr_to_the_images() {
    let (state, inbox, _) = opening();
    let state = opened(&state, &inbox).state.unwrap();
    let body = "![Before](shot:before.png) ![After](shot:after.png)";
    let outcome = ShotsOutcome::Pushed {
        files: vec!["after.png".to_owned()],
        version: "0123456789ab".to_owned(),
    };

    let patch = apply_at(&state, &inbox, &shots_pushed(body, outcome)).unwrap();

    let [Work::EditPr { key, body, .. }] = patch.work.as_slice() else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(key.number, 40);
    assert_eq!(
        body,
        "_Before: screenshot `before.png` not uploaded_ ![After](https://github.com/acme/demo/blob/assets/pr-40/pr-40/after.png?raw=true&v=0123456789ab)"
    );
    let item = &patch.state.unwrap().items[&item_id(ITEM)];
    assert!(item.has_line_since(
        "pushed 1 of 2 screenshot(s) to assets/pr-40: the others are not in .jarvis/shots",
        None
    ));
}

#[test]
fn a_push_that_did_not_run_leaves_plain_lines_and_says_why() {
    let (state, inbox, _) = opening();
    let state = opened(&state, &inbox).state.unwrap();
    let body = "![After](shot:after.png)";

    let patch = apply_at(
        &state,
        &inbox,
        &shots_pushed(body, ShotsOutcome::NotRun("git push exited 128".to_owned())),
    )
    .unwrap();

    let [Work::EditPr { body, .. }] = patch.work.as_slice() else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(body, "_After: screenshot `after.png` not uploaded_");
    let item = &patch.state.unwrap().items[&item_id(ITEM)];
    assert!(item.has_line_since(
        "screenshots not pushed to assets/pr-40: git push exited 128",
        None
    ));
}

#[test]
fn a_late_push_of_another_pr_changes_nothing() {
    let (state, inbox, _) = opening();
    let mut outcome = shots_pushed("![After](shot:after.png)", ShotsOutcome::Guarded);
    if let WorkOutcome::ShotsPushed { key: k, .. } = &mut outcome.outcome {
        *k = key(41);
    }
    assert_eq!(apply_at(&state, &inbox, &outcome), None);
}

/// Issue #115 with #131: new PR text on the open PR that names a screenshot pushes it first;
/// the edit follows the push.
#[test]
fn new_pr_text_with_a_marker_on_an_open_pr_pushes_the_screenshot_first() {
    let (mut state, inbox) = round_sent(&open_case("a person's open thread"));
    state.items.get_mut(&item_id(ITEM)).unwrap().add_line(
        &Timestamp::new("2026-11-01T09:00:00.000Z").unwrap(),
        "PR #31 opened: https://github.com/acme/demo/pull/31".to_owned(),
    );

    let patch = ended(
        &state,
        &inbox,
        &format!(
            "Title: fix: sort the list\n\n![After](shot:after.png)\nReply T1:\nSorted.\nFIXED: {SHA}"
        ),
    );

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::EditPr { .. })),
        "{:?}",
        patch.work
    );
    let push = patch.work.iter().find_map(|work| match work {
        Work::PushShots { key, body, .. } => Some((key.number, body.as_str())),
        _ => None,
    });
    let (number, body) = push.expect("the screenshots' push");
    assert_eq!(number, 31);
    assert!(body.contains("![After](shot:after.png)"), "{body}");
}

// Issue #131 (c): the QA run's screenshots are the "after" shots when the Worker named none.

mod from_qa {
    use super::super::publish::{
        created, landed_with, opened as opened_pr, pushed, pushing_text, qa_passed, resume_landed,
    };
    use super::*;
    use crate::domain::AssetId;
    use crate::domain::inbox::Attachment;
    use crate::domain::item::ChangedPaths;
    use crate::domain::question::{QaRunResult, QaRunVerdict};
    use crate::domain::shots::QaShot;

    const NO_AFTER: &str = "Title: Sort the list\n\n## Summary\n\nIt sorts by name.\n\n## Screenshots\n\n![Before](shot:before.png)\n\n---\nMade with care.";
    const TEMPLATE: &str = "## Summary\n\n## Screenshots\n\n---\nMade with care.";

    /// The QA card of [`qa_passed`], its one test pre-filled by an automated run with a
    /// screenshot (`qa-shot-1` in the asset store).
    fn with_automated_shot(state: &mut HudState) {
        let Some(Question::Qa { tests, .. }) = state.questions.get_mut(&qid("acme-demo-15-qa-1"))
        else {
            panic!("the QA card");
        };
        tests[0].automated = Some(QaRunResult {
            verdict: QaRunVerdict::Passed,
            evidence: "the list is sorted".to_owned(),
            screenshot: Some(Attachment {
                id: AssetId::new("qa-shot-1").unwrap(),
                name: "qa1.png".to_owned(),
                content_type: "image/png".to_owned(),
                size_bytes: 10,
            }),
        });
    }

    /// [`qa_passed`] whose Worker ended with `text`, pushed: the open's patch.
    fn open_with(text: &str, automated: bool) -> (HudState, BTreeMap<InboxId, InboxDoc>, Patch) {
        let (mut state, inbox) = qa_passed();
        if automated {
            with_automated_shot(&mut state);
        }
        let ended = apply_at(
            &state,
            &inbox,
            &polled(ended_row(), &format!("{text}\nREADY: {SHA}"), None),
        )
        .unwrap();
        let landed = pushed(landed_with(TEMPLATE));
        let patch = apply_at(&ended.state.unwrap(), &inbox, &landed).unwrap();
        (patch.state.clone().unwrap(), inbox, patch)
    }

    /// The patch of the PR's open reaching its number (the branch of the publish tests).
    fn open_of_pr(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
        apply_at(state, inbox, &opened_pr(Ok(created()), None, None)).unwrap()
    }

    fn push_of(patch: &Patch) -> (Vec<QaShot>, String) {
        patch
            .work
            .iter()
            .find_map(|work| match work {
                Work::PushShots { qa, body, .. } => Some((qa.clone(), body.clone())),
                _ => None,
            })
            .expect("the screenshots' push")
    }

    #[test]
    fn a_passed_tests_screenshot_is_the_after_shot_when_the_worker_named_none() {
        let (state, inbox, open) = open_with(NO_AFTER, true);
        let body = open
            .work
            .iter()
            .find_map(|work| match work {
                Work::OpenPr { body, .. } => Some(body.clone()),
                _ => None,
            })
            .expect("the open");
        assert!(!body.contains("shot:"), "{body}");
        assert!(
            body.contains("_After: Sorts by name: screenshot `qa-QA1.png` not uploaded_"),
            "{body}"
        );

        let (qa, body) = push_of(&open_of_pr(&state, &inbox));

        assert_eq!(
            qa,
            vec![QaShot {
                file: "qa-QA1.png".to_owned(),
                alt: "After: Sorts by name".to_owned(),
                asset: AssetId::new("qa-shot-1").unwrap(),
            }]
        );
        assert!(
            body.contains("![After: Sorts by name](shot:qa-QA1.png)"),
            "{body}"
        );
        assert!(body.contains("![Before](shot:before.png)"), "{body}");
    }

    #[test]
    fn an_after_shot_of_the_worker_keeps_the_qa_shots_out() {
        let text = NO_AFTER.replace(".png)", ".png) ![After](shot:after.png)");
        let (state, inbox, _) = open_with(&text, true);

        let (qa, body) = push_of(&open_of_pr(&state, &inbox));

        assert_eq!(qa, Vec::new());
        assert!(!body.contains("qa-QA1"), "{body}");
    }

    #[test]
    fn a_test_with_no_automated_screenshot_adds_none() {
        let (state, inbox, _) = open_with(NO_AFTER, false);

        let patch = open_of_pr(&state, &inbox);

        let (qa, _) = push_of(&patch);
        assert_eq!(qa, Vec::new());
    }

    // Issue #131 (d): the publish check.

    const UI_PATH: &str = "ui/src/components/Card.tsx";

    /// acme-demo-15 under `template`, its change touching `path`, pushed with `text`: the ask
    /// or the open.
    fn pushed_text(path: &str, text: &str, template: &str) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
        let (mut state, inbox) = pushing_text(text);
        state.items.get_mut(&item_id(ITEM)).unwrap().changed_paths = Some(ChangedPaths {
            sha: SHA.to_owned(),
            paths: vec![path.to_owned()],
        });
        (
            apply_at(&state, &inbox, &pushed(landed_with(template))).unwrap(),
            inbox,
        )
    }

    fn resume_text(patch: &Patch) -> Option<String> {
        patch.work.iter().find_map(|work| match work {
            Work::Stop { then, .. } => match then.as_deref() {
                Some(Work::Resume { text, .. }) => Some(text.clone()),
                _ => None,
            },
            _ => None,
        })
    }

    const BARE: &str = "Title: Sort the list\n\n## Summary\n\nIt sorts.\n\n## Screenshots\n\nN/A\n\n---\nMade with care.";

    #[test]
    fn a_ui_change_with_no_image_goes_back_to_the_worker_once() {
        let (asked, inbox) = pushed_text(UI_PATH, BARE, TEMPLATE);

        let text = resume_text(&asked).expect("a pr-text message");
        assert!(text.starts_with("pr-text: "), "{text}");
        assert!(text.contains("no screenshot"), "{text}");
        assert!(text.contains(UI_PATH), "{text}");
        assert!(
            !asked
                .work
                .iter()
                .any(|work| matches!(work, Work::OpenPr { .. })),
            "no PR opens yet"
        );

        // The Worker answers with one line and no image: the PR opens, with a line.
        let waits = resume_landed(asked.state.unwrap());
        let answer = polled(
            ended_row(),
            &format!(
                "{}\nREADY: {SHA}",
                BARE.replace("N/A", "The change does not render differently.")
            ),
            None,
        );
        let again = apply_at(&waits, &inbox, &answer).unwrap();
        let open = apply_at(
            &again.state.unwrap(),
            &inbox,
            &pushed(landed_with(TEMPLATE)),
        )
        .unwrap();
        assert!(
            open.work
                .iter()
                .any(|work| matches!(work, Work::OpenPr { .. })),
            "{:?}",
            open.work
        );
        let item = &open.state.unwrap().items[&item_id(ITEM)];
        assert!(
            item.history.values().any(
                |line| line.contains("no screenshot") && line.ends_with("the PR opens with it")
            ),
            "{:?}",
            item.history
        );
    }

    #[test]
    fn a_change_with_no_ui_file_is_not_asked_for_a_screenshot() {
        let (patch, _) = pushed_text("src/sort.rs", BARE, TEMPLATE);
        assert_eq!(resume_text(&patch), None);
    }

    #[test]
    fn a_template_with_no_screenshots_section_asks_for_none() {
        let template = "## Summary\n\n---\nMade with care.";
        let text = "Title: Sort the list\n\n## Summary\n\nIt sorts.\n\n---\nMade with care.";
        let (patch, _) = pushed_text(UI_PATH, text, template);
        assert_eq!(resume_text(&patch), None);
    }

    #[test]
    fn a_body_with_an_image_is_not_asked_again() {
        let text = BARE.replace("N/A", "![After](shot:after.png)");
        let (patch, _) = pushed_text(UI_PATH, &text, TEMPLATE);
        assert_eq!(resume_text(&patch), None);
    }

    #[test]
    fn the_qa_runs_screenshot_answers_the_check() {
        let (mut state, inbox) = qa_passed();
        with_automated_shot(&mut state);
        state.items.get_mut(&item_id(ITEM)).unwrap().changed_paths = Some(ChangedPaths {
            sha: SHA.to_owned(),
            paths: vec![UI_PATH.to_owned()],
        });
        let ended = apply_at(
            &state,
            &inbox,
            &polled(ended_row(), &format!("{BARE}\nREADY: {SHA}"), None),
        )
        .unwrap();

        let patch = apply_at(
            &ended.state.unwrap(),
            &inbox,
            &pushed(landed_with(TEMPLATE)),
        )
        .unwrap();

        assert_eq!(resume_text(&patch), None);
        assert!(
            patch
                .work
                .iter()
                .any(|work| matches!(work, Work::OpenPr { .. }))
        );
    }
}
