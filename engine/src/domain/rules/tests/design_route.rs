use super::*;
use crate::domain::answers::SUPERSEDED;
use crate::domain::carry::examples;
use crate::domain::commands::ITEM_SKIPPED;
use crate::domain::design::{
    EXISTING, GENERATE, NOT_A_PICK, NOT_A_URL, OWN_DESIGN, OWN_DESIGN_VALUE, Proposals,
    REVISE_OPTION, Round, is_pick, is_route, no_proposals, route_choice,
};
use crate::domain::rating::Design;
use crate::domain::worker::{Role, start_facts};

const ITEM: &str = "acme-demo-15";

/// The Design artifact of acme-demo-15's proposals (issue #26).
const ARTIFACT: &str = "https://claude.ai/artifact/d15";

/// The design Agent's first round: one Design artifact, an artboard per proposal (issue #26).
const PROPOSALS: &str = "Three proposals, one artboard each.\nPROPOSALS:\n\
    https://claude.ai/artifact/d15\n\
    Sections with a side index\n\
    Cards per setting\n\
    One long form with anchors";

/// The same proposals as a block from before issue #26: one artifact each.
const OLD_PROPOSALS: &str = "Three proposals, each published.\nPROPOSALS:\n\
    Sections with a side index https://example.test/p1\n\
    Cards per setting https://example.test/p2\n\
    One long form with anchors https://example.test/p3";

/// acme-demo-15's rating says a design is needed.
fn needs_design(state: &mut HudState) {
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.rating.as_mut().unwrap().design = Design::Needed;
}

/// A waiting Run past its gate's Yes, acme-demo-15 needing a design with its route
/// `choice` open, acme-demo-16 rated with no Question; no Worker yet.
fn routed() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (mut state, inbox) = past_gate();
    needs_design(&mut state);
    let route = route_choice(&state.items[&item_id(ITEM)], &item_id(ITEM), &now());
    let route_id = qid("acme-demo-15-1");
    state.questions.insert(route_id.clone(), route);
    (state, inbox, route_id)
}

/// The answer `text` (doc `doc`) to `question` taken over the agents Setup: the
/// patch, and the inbox with the doc as the patch left it.
fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    question: &QuestionId,
    doc: &str,
    text: &str,
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let asked = &state.questions[question];
    let doc_id = id(doc);
    let answer: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": question.as_str(),
        "questionAskedAt": asked.asked_at(), "answer": text, "attachments": [],
        "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), answer.clone());
    let taking = in_agents_context(|ctx| {
        take(
            &with_rows(state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &doc_id,
            &answer,
            ctx,
            BoardCommit::Landed,
        )
    });
    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}");
    };
    inbox.extend(patch.inbox.clone());
    (patch, inbox)
}

/// The kinds of `patch`'s starts of acme-demo-15.
fn starts_of(patch: &Patch) -> Vec<&StartKind> {
    patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Dispatch { item, kind, .. } if item.as_str() == ITEM => Some(kind),
            _ => None,
        })
        .collect()
}

/// `{design}` of acme-demo-15's first start in `state`.
fn design_of(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Option<String> {
    start_facts(state, inbox, &item_id(ITEM), None, &StartKind::First)
        .unwrap()
        .design
}

/// acme-demo-15's route answered Generate and its design Agent running, on the agents
/// Setup's flow (step 4b on; no copy of the flow an earlier start took).
fn design_running() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, mut inbox) = running();
    needs_design(&mut state);
    state.items.get_mut(&item_id(ITEM)).unwrap().flow_run = None;
    let route = route_choice(&state.items[&item_id(ITEM)], &item_id(ITEM), &now());
    inbox.insert(
        id("1793534400301-answer-r"),
        taken_answer("acme-demo-15-1", &route, GENERATE),
    );
    state.questions.insert(qid("acme-demo-15-1"), route);
    let worker = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.role = Some(Role::Design);
    (state, inbox)
}

/// The design Agent's turn ended on [`PROPOSALS`]: the pick is asked.
fn proposed() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, inbox) = design_running();
    let patch = apply_at(&state, &inbox, &polled(ended_row(), PROPOSALS, None)).unwrap();
    let pick = patch.asked[0].clone();
    (patch.state.unwrap(), inbox, pick)
}

/// 2C-U1: the route `choice` is asked when the rating lands, with its Questions,
/// under a Setup with a design check; without it the design reads `none` (2C-P4). The rating's
/// first Question alone rings: one notify a wave (issue #13).
#[test]
fn a_needed_design_rating_asks_the_route_with_its_questions() {
    let (state, inbox) = on_board(vec![row("acme/demo", 15), row("acme/demo", 16)]);
    let done = RatingOutcome::Done {
        rating: examples::rating(15, "sonnet/high", "standard", "needed"),
        hash: hash("h15"),
        decided: decided(),
    };
    let landed = rated_result(ITEM, done);

    let patch = in_agents_context(|ctx| {
        apply(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &landed,
            ctx,
        )
    })
    .unwrap();

    let next = patch.state.unwrap();
    let asked: Vec<&Question> = patch.asked.iter().map(|q| &next.questions[q]).collect();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0].text(), "Which column first?");
    let routes: Vec<&Question> = next.questions.values().filter(|q| is_route(q)).collect();
    assert_eq!(routes.len(), 1, "{routes:?}");
    assert_eq!(routes[0].text(), "Issue 15: how do we get a design?");

    let bare = apply_at(&state, &inbox, &landed).unwrap();
    assert_eq!(bare.asked.len(), 1, "no design.check: no route");
}

/// The route's answer as an existing design's URL is taken: no Agent, the Item's own
/// Worker starts with that URL as `{design}`.
#[test]
fn an_existing_url_fills_design_and_starts_no_agent() {
    let (state, inbox, route) = routed();
    let url = "https://example.test/settings-v2";

    let (patch, inbox) = answered(&state, &inbox, &route, "1793534400302-answer-r", url);

    assert_eq!(
        note_of_any(&patch.inbox[&id("1793534400302-answer-r")]),
        None
    );
    assert_eq!(starts_of(&patch), vec![&StartKind::First]);
    assert_eq!(
        design_of(&patch.state.unwrap(), &inbox),
        Some(url.to_owned())
    );
}

/// 2C-U10: "existing" picked as its option's text names no URL: taken with that note,
/// and the route asked again under a new id; nothing starts.
#[test]
fn the_existing_option_as_its_text_asks_again_under_a_new_id() {
    let (state, inbox, route) = routed();

    let (patch, _) = answered(&state, &inbox, &route, "1793534400302-answer-r", EXISTING);

    assert_eq!(
        note_of_any(&patch.inbox[&id("1793534400302-answer-r")]),
        Some(NOT_A_URL)
    );
    assert_eq!(patch.asked.len(), 1);
    assert_ne!(patch.asked[0], route);
    assert_eq!(starts_of(&patch), Vec::<&StartKind>::new());
    let next = patch.state.unwrap();
    assert!(is_route(&next.questions[&patch.asked[0]]));
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_ANSWER)
    );
}

/// A route refused with [`NOT_A_URL`] and asked again, then the Item rated again (its
/// text changed): the open re-ask goes with the old rating's Questions, and the noted
/// answer routes nothing, so the route is asked again.
#[test]
fn a_re_rating_after_a_refused_route_asks_the_route_again() {
    let (state, inbox) = on_board(vec![row("acme/demo", 15), row("acme/demo", 16)]);
    let landed = || {
        rated_result(
            ITEM,
            RatingOutcome::Done {
                rating: examples::rating(15, "sonnet/high", "standard", "needed"),
                hash: hash("h15"),
                decided: decided(),
            },
        )
    };
    let first = in_agents_context(|ctx| {
        apply(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &landed(),
            ctx,
        )
    })
    .unwrap();
    let first_state = first.state.unwrap();
    let route = first_state
        .questions
        .iter()
        .find(|(_, q)| is_route(q))
        .map(|(id, _)| id.clone())
        .unwrap();
    let (refused, inbox) = answered(
        &first_state,
        &inbox,
        &route,
        "1793534400302-answer-r",
        EXISTING,
    );
    let refused = refused.state.unwrap();

    let again = in_agents_context(|ctx| {
        apply(
            &with_rows(&refused, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &landed(),
            ctx,
        )
    })
    .unwrap();

    let next = again.state.unwrap();
    let routes: Vec<&QuestionId> = next
        .questions
        .iter()
        .filter(|(id, q)| is_route(q) && !inbox.values().any(|doc| doc.question() == Some(*id)))
        .map(|(id, _)| id)
        .collect();
    assert_eq!(routes.len(), 1, "{routes:?}");
    assert_ne!(routes[0], &route);
}

/// Review Focus 3: a route answered again after it was asked again is
/// [`SUPERSEDED`], and one answered after the Item's `skip` [`ITEM_SKIPPED`]: neither
/// is read, asks again or starts anything.
#[test]
fn a_route_answer_after_ask_again_or_skip_is_not_read() {
    let (state, inbox, route) = routed();
    let (patch, inbox) = answered(&state, &inbox, &route, "1793534400302-answer-r", EXISTING);
    let asked_again = patch.state.unwrap();

    let (late, _) = answered(
        &asked_again,
        &inbox,
        &route,
        "1793534400303-answer-r",
        OWN_DESIGN,
    );
    assert_eq!(
        note_of_any(&late.inbox[&id("1793534400303-answer-r")]),
        Some(SUPERSEDED)
    );
    assert_eq!((late.asked.len(), starts_of(&late).len()), (0, 0));

    let (doc_id, skip) = command("skip", Some(ITEM));
    let skipped = taken_patch(&state, &inbox, &doc_id, &skip).state.unwrap();
    let late_id = id("1793534400304-answer-r");
    let late: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": route.as_str(),
        "questionAskedAt": state.questions[&route].asked_at(), "answer": OWN_DESIGN,
        "attachments": [], "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    let mut inbox = inbox.clone();
    inbox.insert(late_id.clone(), late.clone());
    let taking = in_agents_context(|ctx| {
        take(
            &with_rows(&skipped, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &late_id,
            &late,
            ctx,
            BoardCommit::Landed,
        )
    });
    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}");
    };
    assert_eq!(note_of_any(&patch.inbox[&late_id]), Some(ITEM_SKIPPED));
    assert_eq!((patch.asked.len(), starts_of(&patch).len()), (0, 0));
}

/// The Worker's-own-design route fills `{design}` with its sentence (Ruling 2C-P8).
#[test]
fn the_own_design_route_fills_its_sentence() {
    let (state, inbox, route) = routed();

    let (patch, inbox) = answered(&state, &inbox, &route, "1793534400302-answer-r", OWN_DESIGN);

    assert_eq!(
        note_of_any(&patch.inbox[&id("1793534400302-answer-r")]),
        None
    );
    assert_eq!(starts_of(&patch), vec![&StartKind::First]);
    assert_eq!(
        design_of(&patch.state.unwrap(), &inbox),
        Some(OWN_DESIGN_VALUE.to_owned())
    );
}

/// 2C-U9, issue #26: the design Agent's `PROPOSALS:` block asks the pick of round 1 with its
/// Design artifact as the `link`, one option per artboard name and the revise last (issue #3),
/// and puts the artifact in the Item's links once; the Agent is `done` and the Item waits for
/// the pick.
#[test]
fn proposals_ask_the_pick_and_add_the_links() {
    let (state, inbox) = design_running();

    let patch = apply_at(&state, &inbox, &polled(ended_row(), PROPOSALS, None)).unwrap();

    assert_eq!(patch.asked.len(), 1);
    assert_eq!(starts_of(&patch), Vec::<&StartKind>::new());
    let next = patch.state.unwrap();
    let pick = &next.questions[&patch.asked[0]];
    assert!(is_pick(pick));
    let Question::Choice {
        question,
        options,
        round,
        link,
        ..
    } = pick
    else {
        panic!("not a choice: {pick:?}");
    };
    assert_eq!(question, "Issue 15: which design?");
    assert_eq!(
        options,
        &[
            "Sections with a side index",
            "Cards per setting",
            "One long form with anchors",
            REVISE_OPTION,
        ]
    );
    assert_eq!(link.as_deref(), Some(ARTIFACT));
    assert_eq!(*round, Some(1));
    let item = &next.items[&item_id(ITEM)];
    let links: Vec<(&str, &str)> = item
        .links
        .iter()
        .flatten()
        .map(|link| (link.label.as_str(), link.url.as_str()))
        .collect();
    assert_eq!(links, [("Design proposals", ARTIFACT)]);
    assert_eq!(item.next.as_deref(), Some(WAITS_FOR_ANSWER));
    assert!(
        item.history
            .values()
            .any(|line| line == "design: 3 proposals"),
        "{:?}",
        item.history
    );
    let worker = worker_of(&next, ITEM);
    assert_eq!(
        (worker.role, worker.state),
        (Some(Role::Design), WorkerState::Done)
    );
}

/// Issue #26's fallback: a block from before it (one `<title> <url>` line per proposal, a
/// design Agent started on the older prompt) still asks the pick, one `<title> <url>` option
/// each and no `link`, and links each proposal under its title; its option starts the Item's
/// Worker with that URL.
#[test]
fn an_older_block_asks_a_pick_of_one_link_per_proposal() {
    let (state, inbox) = design_running();

    let patch = apply_at(&state, &inbox, &polled(ended_row(), OLD_PROPOSALS, None)).unwrap();

    let next = patch.state.unwrap();
    let pick_id = patch.asked[0].clone();
    let Question::Choice { options, link, .. } = &next.questions[&pick_id] else {
        panic!("not a choice: {:?}", next.questions[&pick_id]);
    };
    assert_eq!(
        options,
        &[
            "Sections with a side index https://example.test/p1",
            "Cards per setting https://example.test/p2",
            "One long form with anchors https://example.test/p3",
            REVISE_OPTION,
        ]
    );
    assert_eq!(*link, None);
    let links: Vec<(&str, &str)> = next.items[&item_id(ITEM)]
        .links
        .iter()
        .flatten()
        .map(|link| (link.label.as_str(), link.url.as_str()))
        .collect();
    assert_eq!(
        links,
        [
            ("Sections with a side index", "https://example.test/p1"),
            ("Cards per setting", "https://example.test/p2"),
            ("One long form with anchors", "https://example.test/p3"),
        ]
    );

    let (patch, inbox) = answered(
        &next,
        &inbox,
        &pick_id,
        "1793534400304-answer-p",
        "Cards per setting https://example.test/p2",
    );
    assert_eq!(starts_of(&patch), vec![&StartKind::First]);
    assert_eq!(
        design_of(&patch.state.unwrap(), &inbox),
        Some("https://example.test/p2".to_owned())
    );
}

/// Final review, finding 3: the owner edits the issue while the proposals are open.
/// The poll's change does not rate the Item again: its proposals' links, its open pick
/// and its design Agent stay, and no second design Agent starts.
#[test]
fn an_edit_while_the_pick_is_open_rates_nothing_and_starts_no_second_design_agent() {
    let (state, inbox, pick) = proposed();
    let mut read = change(vec![row("acme/demo", 15), row("acme/demo", 16)]);
    read.hashes = BTreeMap::from([(item_id(ITEM), hash("h-edited"))]);

    let patch = in_agents_context(|ctx| {
        apply(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &result(START, WorkOutcome::Changed(read)),
            ctx,
        )
    })
    .unwrap();

    assert!(
        !patch.work.iter().any(|work| matches!(
            work,
            Work::Rate { item, .. } | Work::Dispatch { item, .. } if item.as_str() == ITEM
        )),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(next.questions.get(&pick), state.questions.get(&pick));
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.links, state.items[&item_id(ITEM)].links);
    assert_eq!(item.rating, state.items[&item_id(ITEM)].rating);
    assert_eq!(worker_of(&next, ITEM).role, Some(Role::Design));
}

/// Review Focus 1: a `PROPOSALS:` block with no line, six lines, a line without a
/// URL or one without a title is no pick: the Item blocks "no proposals: <reason>",
/// the Agent `failed`, nothing asked or started.
#[test]
fn a_malformed_proposals_block_blocks_no_proposals() {
    let six = (1..=6)
        .map(|k| format!("Proposal {k} https://example.test/p{k}"))
        .collect::<Vec<_>>()
        .join("\n");
    for (text, reason) in [
        (
            "Nothing came of it.\nPROPOSALS:".to_owned(),
            "no proposal line",
        ),
        (format!("PROPOSALS:\n{six}"), "more than 5 proposals"),
        (
            "PROPOSALS:\nSections with a side index".to_owned(),
            "a line without a URL",
        ),
        (
            "PROPOSALS:\nhttps://example.test/p1".to_owned(),
            "no artboard line",
        ),
        (
            "PROPOSALS:\nCards https://example.test/p1\nhttps://example.test/p2".to_owned(),
            "a line without a title",
        ),
        (
            format!("PROPOSALS:\n{ARTIFACT}\nCards\nGrid https://example.test/p2"),
            "an artboard line with a URL",
        ),
        (
            format!("PROPOSALS:\n{ARTIFACT}\nCards\ncards"),
            "two artboards with one name",
        ),
    ] {
        let (state, inbox) = design_running();

        let patch = apply_at(&state, &inbox, &polled(ended_row(), &text, None)).unwrap();

        assert_eq!(patch.asked, Vec::<QuestionId>::new(), "{text}");
        assert_eq!(patch.work, Vec::<Work>::new(), "{text}");
        let next = patch.state.unwrap();
        let item = &next.items[&item_id(ITEM)];
        assert_eq!(item.class, Class::Blocked, "{text}");
        assert_eq!(item.next, Some(no_proposals(reason)), "{text}");
        assert_eq!(worker_of(&next, ITEM).state, WorkerState::Failed, "{text}");
        assert!(item.links.is_none(), "{text}");
    }
}

/// 2C-P9 (the user's ruling of 2026-11-15: at once, no escalation step): the design Agent's
/// `BLOCKED:` blocks the Item "no proposals: <reason>"; `retry` starts the design Agent again
/// (Task 7's arm, 2C-U7).
#[test]
fn the_agents_blocked_blocks_no_proposals_with_its_reason() {
    let (state, inbox) = design_running();
    let text = "I could not publish.\nBLOCKED: the Artifact tool is not available";

    let patch = apply_at(&state, &inbox, &polled(ended_row(), text, None)).unwrap();

    assert_eq!(patch.work, Vec::<Work>::new(), "no escalation");
    let blocked = patch.state.unwrap();
    let item = &blocked.items[&item_id(ITEM)];
    assert_eq!(
        (item.class, item.next.as_deref(), item.tier),
        (
            Class::Blocked,
            Some("no proposals: the Artifact tool is not available"),
            Some(cell("c2/high"))
        )
    );
    assert_eq!(worker_of(&blocked, ITEM).state, WorkerState::Failed);

    let (doc_id, retry) = command("retry", Some(ITEM));
    let patch = taken_patch(&blocked, &inbox, &doc_id, &retry);
    let (_, then) = stop_of(&patch);
    assert!(
        matches!(
            then,
            Some(Work::Dispatch {
                kind: StartKind::Agent { role: Role::Design },
                ..
            })
        ),
        "{then:?}"
    );
}

/// The pick's answer, an artboard's name (issue #26), is taken and the Item's own Worker starts
/// with the Design artifact and that artboard as `{design}`; an answer that names no proposal
/// nor URL asks it again under a new id, with its link.
#[test]
fn the_picked_artboard_fills_design() {
    let (state, inbox, pick) = proposed();

    let (again, _) = answered(
        &state,
        &inbox,
        &pick,
        "1793534400303-answer-p",
        "the second one",
    );
    assert_eq!(
        note_of_any(&again.inbox[&id("1793534400303-answer-p")]),
        Some(NOT_A_PICK)
    );
    assert_eq!(again.asked.len(), 1);
    assert_ne!(again.asked[0], pick);
    let asked = &again.state.as_ref().unwrap().questions[&again.asked[0]];
    assert!(is_pick(asked));
    assert!(
        matches!(asked, Question::Choice { link: Some(link), .. } if link == ARTIFACT),
        "{asked:?}"
    );
    assert_eq!(starts_of(&again), Vec::<&StartKind>::new());

    let (patch, inbox) = answered(
        &state,
        &inbox,
        &pick,
        "1793534400304-answer-p",
        "Cards per setting",
    );

    assert_eq!(
        note_of_any(&patch.inbox[&id("1793534400304-answer-p")]),
        None
    );
    assert_eq!(starts_of(&patch), vec![&StartKind::First]);
    let next = patch.state.unwrap();
    assert_eq!(worker_of(&next, ITEM).role, None, "the Item's own Worker");
    assert_eq!(
        design_of(&next, &inbox),
        Some("https://claude.ai/artifact/d15, its artboard \"Cards per setting\"".to_owned())
    );
}

/// The answer that asks for a new round of proposals (issue #3).
const REVISE: &str = "Revise: denser table, no cards";

/// The design Agent's second round of proposals: two new artboards of the same Design artifact
/// (issue #26).
const ROUND_2: &str = "Two denser ones.\nPROPOSALS:\n\
    https://claude.ai/artifact/d15\n\
    Dense table\n\
    Dense table with a side index";

/// [`proposed`]'s pick answered [`REVISE`], and the design Agent of round 2 running as the
/// one of round 1 ran.
fn revised() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox, pick) = proposed();
    let (patch, inbox) = answered(&state, &inbox, &pick, "1793534400305-answer-p", REVISE);
    let mut next = patch.state.unwrap();
    let (running, _) = design_running();
    next.items.get_mut(&item_id(ITEM)).unwrap().worker =
        running.items[&item_id(ITEM)].worker.clone();
    (next, inbox)
}

/// Issue #3: the pick's `Revise: <feedback>` is taken and starts the design Agent again, its
/// start's facts naming the round's proposals and the feedback; no Worker starts and no design
/// is picked.
#[test]
fn a_revise_answer_starts_the_design_agent_again_with_the_round() {
    let (state, inbox, pick) = proposed();

    let (patch, inbox) = answered(&state, &inbox, &pick, "1793534400305-answer-p", REVISE);

    assert_eq!(
        note_of_any(&patch.inbox[&id("1793534400305-answer-p")]),
        None
    );
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    assert_eq!(
        starts_of(&patch),
        vec![&StartKind::Agent { role: Role::Design }]
    );
    let next = patch.state.unwrap();
    let agent = StartKind::Agent { role: Role::Design };
    let facts = start_facts(&next, &inbox, &item_id(ITEM), None, &agent).unwrap();
    assert_eq!(
        facts.design_rounds,
        vec![Round {
            proposals: Proposals::Artboards {
                artifact: ARTIFACT.to_owned(),
                names: vec![
                    "Sections with a side index".to_owned(),
                    "Cards per setting".to_owned(),
                    "One long form with anchors".to_owned(),
                ],
            },
            feedback: "denser table, no cards".to_owned(),
        }]
    );
    assert_eq!(design_of(&next, &inbox), None, "no design is picked");
}

/// Issue #3: round 2's proposals ask the pick of round 2 (its line names the round), with the
/// revise again; a pick of it starts the Item's own Worker with its URL.
#[test]
fn the_next_rounds_proposals_ask_its_pick_and_a_pick_starts_the_worker() {
    let (state, inbox) = revised();

    let patch = apply_at(&state, &inbox, &polled(ended_row(), ROUND_2, None)).unwrap();

    assert_eq!(patch.asked.len(), 1);
    let pick = patch.asked[0].clone();
    let next = patch.state.unwrap();
    let Question::Choice {
        round,
        options,
        link,
        ..
    } = &next.questions[&pick]
    else {
        panic!("not a choice: {:?}", next.questions[&pick]);
    };
    assert_eq!(*round, Some(2));
    assert_eq!(
        options,
        &[
            "Dense table",
            "Dense table with a side index",
            REVISE_OPTION
        ]
    );
    assert_eq!(
        link.as_deref(),
        Some(ARTIFACT),
        "every round in one artifact"
    );
    let item = &next.items[&item_id(ITEM)];
    assert!(
        item.history
            .values()
            .any(|line| line == "design: 2 proposals, round 2"),
        "{:?}",
        item.history
    );
    assert_eq!(item.next.as_deref(), Some(WAITS_FOR_ANSWER));

    let (patch, inbox) = answered(
        &next,
        &inbox,
        &pick,
        "1793534400306-answer-p",
        "Dense table",
    );

    assert_eq!(starts_of(&patch), vec![&StartKind::First]);
    assert_eq!(
        design_of(&patch.state.unwrap(), &inbox),
        Some("https://claude.ai/artifact/d15, its artboard \"Dense table\"".to_owned())
    );
}

/// Issue #3: the revise option picked as is has no feedback: it is noted and the pick asked
/// again in its own round, nothing started.
#[test]
fn the_revise_option_alone_asks_the_pick_again_in_its_round() {
    let (state, inbox, pick) = proposed();

    let (again, _) = answered(
        &state,
        &inbox,
        &pick,
        "1793534400305-answer-p",
        REVISE_OPTION,
    );

    assert_eq!(
        note_of_any(&again.inbox[&id("1793534400305-answer-p")]),
        Some(NOT_A_PICK)
    );
    assert_eq!(starts_of(&again), Vec::<&StartKind>::new());
    let asked = &again.state.as_ref().unwrap().questions[&again.asked[0]];
    assert!(is_pick(asked));
    assert!(
        matches!(asked, Question::Choice { round: Some(1), .. }),
        "{asked:?}"
    );
}
