//! Review desk Task 6a: the Reviews start card. A review item costs no token and connects
//! nothing before Start lists it at its head; the card lists every review item that waits on
//! the user, Not now and a row left out keep their rows for the next card, and only a new row
//! asks one.

use super::*;

use crate::domain::Item;
use crate::domain::change_facts::{ChangeFacts, ChangeKind};
use crate::domain::review_items::{ReviewHit, ReviewStart, SentVerdict};
use crate::domain::review_start::note;
use crate::domain::review_write::ReviewEvent;
use crate::domain::start_card::GateStep;

/// The head every review PR below was listed at.
pub(super) const HEAD: &str = "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5";
/// A later push.
const NEWER: &str = "9e8d7c6b5a49382716059f8e7d6c5b4a39281706";

/// The review search's PR #`n` of `repo`, a teammate's, at [`HEAD`].
pub(super) fn hit(repo: &str, n: u32) -> ReviewHit {
    ReviewHit {
        repo: RepoName::new(repo).unwrap(),
        n,
        title: format!("Change {n}"),
        created_at: now(),
        head: HEAD.to_owned(),
        base: "main".to_owned(),
        draft: false,
        head_in_fork: Some(false),
        author: "teammate-a".to_owned(),
        author_is_bot: false,
    }
}

/// The search's row of [`hit`], as the Class table makes it.
pub(super) fn review_row(repo: &str, n: u32) -> Row {
    let found = hit(repo, n);
    let mut row = row(repo, n);
    row.key = None;
    row.class = Class::InReview;
    row.title.clone_from(&found.title);
    row.review = Some(found);
    row
}

/// An open Reviews batch `b1`, begun with its repositories confirmed (or none connected), its
/// first search not read yet.
pub(super) fn reviews_begun(connected: bool) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = if connected {
        begin(&HudState::default(), START)
    } else {
        begin_unconnected(&HudState::default(), START)
    };
    let batch = state.workspace.live_mut().unwrap();
    batch.source = crate::domain::Source::Reviews {};
    (state, inbox)
}

/// [`reviews_begun`] with its search `rows` read: the read's patch and the state after it.
pub(super) fn searched(
    rows: Vec<Row>,
    connected: bool,
) -> (Patch, HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = reviews_begun(connected);
    let patch = apply_at(&state, &inbox, &result(START, board(rows))).unwrap();
    let after = patch.state.clone().unwrap();
    (patch, after, inbox)
}

/// The Settled of `state`.
pub(super) fn settle(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Option<Patch> {
    apply_at(state, inbox, &result(START, WorkOutcome::Settled))
}

/// A Reviews batch whose search listed acme/api#1 and #2, and the card its Settled asked.
fn carded() -> (QuestionId, HudState, BTreeMap<InboxId, InboxDoc>) {
    let (_, state, inbox) = searched(
        vec![review_row("acme/api", 1), review_row("acme/api", 2)],
        true,
    );
    let patch = settle(&state, &inbox).unwrap();
    assert_eq!(patch.asked, [qid("b1-1")], "the card rings once");
    (qid("b1-1"), patch.state.unwrap(), inbox)
}

/// The rows' Items of the card `card` of `state`.
fn rows_of(state: &HudState, card: &QuestionId) -> Vec<String> {
    let Question::Start { rows, .. } = &state.questions[card] else {
        panic!("{:?}", state.questions[card]);
    };
    rows.iter().map(|row| row.item.to_string()).collect()
}

/// The open start cards of `state`: `b1-<k>` with no answer in `inbox`.
fn open_cards(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Vec<String> {
    state
        .questions
        .iter()
        .filter(|(id, question)| is_gate(id, question))
        .filter(|(id, question)| !crate::domain::hold::answered(id, question, inbox))
        .map(|(id, _)| id.to_string())
        .collect()
}

/// `answer` to the card `card` of `state`, leaving `left_out` out, taken: its patch and the
/// inbox with it.
fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    card: &QuestionId,
    answer: &str,
    left_out: &[&str],
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (_, mut doc) = answer_to(state, card, answer);
    // One doc per card: a second answer under the first's id would take the first back.
    let doc_id = id(&format!(
        "1793534400300-answer-{}",
        card.as_str().replace('-', "k")
    ));
    if let InboxDoc::Answer { left_out: out, .. } = &mut doc {
        *out = left_out.iter().map(|item| item_id(item)).collect();
    }
    let patch = taken_patch(state, inbox, &doc_id, &doc);
    let mut after = inbox.clone();
    after.insert(doc_id, doc);
    after.extend(patch.inbox.clone());
    (patch, after)
}

/// `state` with a new review item acme/api#`n` the search listed.
fn listed_too(state: &mut HudState, n: u32) {
    let mut item: Item = crate::domain::board::item_of(&review_row("acme/api", n));
    item.batch = Some(first_batch());
    state.items.insert(
        ItemId::of_issue(&RepoName::new("acme/api").unwrap(), n),
        item,
    );
}

pub(super) fn review_mut<'a>(
    state: &'a mut HudState,
    item: &str,
) -> &'a mut crate::domain::review_items::RequestedReview {
    state
        .items
        .get_mut(&item_id(item))
        .unwrap()
        .requested_review
        .as_mut()
        .unwrap()
}

/// What the rows of `state` are now, through the domain's own rule.
fn rows_now(state: &HudState) -> Vec<String> {
    crate::domain::review_start::rows(state, &now())
        .into_iter()
        .map(|row| row.item.to_string())
        .collect()
}

/// acme-api-1 started at [`HEAD`] in request round 0, with the user's verdict `event` on it.
fn started_with(event: ReviewEvent) -> HudState {
    let (_, mut state, _) = searched(vec![review_row("acme/api", 1)], true);
    let review = review_mut(&mut state, "acme-api-1");
    review.started = Some(ReviewStart {
        head: HEAD.to_owned(),
        request: 0,
        card: qid("b1-1"),
        at: now(),
        automatic: false,
        answered: false,
        kept: false,
        by_rule: false,
    });
    review.verdict = Some(SentVerdict {
        event,
        commit: HEAD.to_owned(),
        at: Some(now()),
        on_github: false,
    });
    state
}

fn is_read_or_token(work: &Work) -> bool {
    matches!(
        work,
        Work::Rate { .. }
            | Work::ReadSetup { .. }
            | Work::ReadAccess { .. }
            | Work::CloneRepo { .. }
            | Work::Dispatch { .. }
    )
}

/// No token before Start: the search's PRs are never rated, and its Settled asks one start
/// card whose rows are reads, not Worker starts.
#[test]
fn the_search_asks_a_reviews_start_card_with_no_rating() {
    let (patch, state, inbox) = searched(
        vec![review_row("acme/api", 1), review_row("acme/api", 2)],
        true,
    );
    assert_eq!(rates(&patch), Vec::<&str>::new());

    let settled = settle(&state, &inbox).unwrap();
    assert_eq!(rates(&settled), Vec::<&str>::new());
    let next = settled.state.unwrap();
    let Question::Start { rows, note, .. } = &next.questions[&qid("b1-1")] else {
        panic!("{:?}", next.questions);
    };
    assert_eq!(rows.len(), 2);
    for row in rows {
        assert_eq!(row.tier, None);
        assert!(row.review, "{row:?}");
        assert_eq!(row.flow.as_str(), "review-request");
        assert_eq!(row.flows, Vec::new());
        assert_eq!(row.host, None);
        assert_eq!(row.follows, None);
        assert!(!row.starts_now);
    }
    assert_eq!(note.as_deref(), Some("2 new: 2 quick reads"));
    assert_eq!(
        next.workspace.batches[&first_batch()].state,
        BatchState::Open
    );
}

/// The first card rings one `notify`; a Settled that finds the same rows keeps it, quietly.
#[test]
fn a_reviews_start_card_rings_once() {
    let (_, state, inbox) = carded();
    let again = settle(&state, &inbox);
    let asked = again.as_ref().map(|patch| patch.asked.clone());
    assert!(
        asked.is_none_or(|asked| asked.is_empty()),
        "{:?}",
        again.map(|patch| patch.asked)
    );
}

/// A PR that went back to draft asks no review: the card lists no draft.
#[test]
fn a_reviews_card_lists_no_draft_pr() {
    let (_, mut state, inbox) = searched(
        vec![review_row("acme/api", 1), review_row("acme/api", 2)],
        true,
    );
    review_mut(&mut state, "acme-api-2").draft = true;
    let next = settle(&state, &inbox).unwrap().state.unwrap();
    assert_eq!(rows_of(&next, &qid("b1-1")), ["acme-api-1"]);
}

/// Not now keeps every row where it was: no left-out line, no skip, and the batch goes on;
/// a new PR asks a card again, which lists the earlier rows too.
#[test]
fn not_now_keeps_review_rows_todo_and_a_new_pr_asks_again() {
    let (card, state, inbox) = carded();
    let (patch, inbox) = answered(&state, &inbox, &card, "Not now", &[]);
    let mut next = patch.state.clone().unwrap_or(state);
    for item in ["acme-api-1", "acme-api-2"] {
        let item = &next.items[&item_id(item)];
        assert_eq!(item.class, Class::InReview);
        assert_ne!(
            item.next.as_deref(),
            Some(crate::domain::start_card::LEFT_OUT)
        );
        assert_eq!(item.requested_review.as_ref().unwrap().started, None);
    }
    let note = patch.inbox.values().find_map(|doc| match doc {
        InboxDoc::Answer { note, .. } => Some(note.clone()),
        _ => None,
    });
    assert_eq!(note, Some(None), "no LEFT_OUT_ALL");

    listed_too(&mut next, 3);
    let asked = settle(&next, &inbox).unwrap();
    assert_eq!(asked.asked, [qid("b1-2")]);
    let after = asked.state.unwrap();
    assert_eq!(
        rows_of(&after, &qid("b1-2")),
        ["acme-api-1", "acme-api-2", "acme-api-3"]
    );
}

/// After Not now, only a new row asks a card again: Settled after Settled asks none.
#[test]
fn not_now_asks_no_card_again_until_a_new_row() {
    let (card, state, inbox) = carded();
    let (patch, inbox) = answered(&state, &inbox, &card, "Not now", &[]);
    let next = patch.state.unwrap_or(state);
    for _ in 0..2 {
        let settled = settle(&next, &inbox);
        let after = settled
            .as_ref()
            .and_then(|patch| patch.state.clone())
            .unwrap_or_else(|| next.clone());
        assert_eq!(open_cards(&after, &inbox), Vec::<String>::new());
        assert!(settled.is_none_or(|patch| patch.asked.is_empty()));
    }
}

/// A row left out at Start is not started and not left out of the batch: the next card, which
/// a new PR asks, lists it again, and not the started one.
#[test]
fn a_row_left_out_at_start_stays_todo() {
    let (card, state, inbox) = carded();
    let (patch, inbox) = answered(&state, &inbox, &card, "Start", &["acme-api-2"]);
    let mut next = patch.state.unwrap();
    let left = &next.items[&item_id("acme-api-2")];
    assert_eq!(left.class, Class::InReview);
    assert_ne!(
        left.next.as_deref(),
        Some(crate::domain::start_card::LEFT_OUT)
    );
    assert_eq!(left.requested_review.as_ref().unwrap().started, None);
    assert!(
        next.items[&item_id("acme-api-1")]
            .requested_review
            .as_ref()
            .unwrap()
            .started
            .is_some()
    );
    // No new row: no card.
    let quiet = settle(&next, &inbox);
    assert!(quiet.is_none_or(|patch| patch.asked.is_empty()));

    listed_too(&mut next, 3);
    let asked = settle(&next, &inbox).unwrap();
    let card = asked.asked.first().cloned().unwrap();
    assert_eq!(
        rows_of(asked.state.as_ref().unwrap(), &card),
        ["acme-api-2", "acme-api-3"]
    );
}

/// A new PR while a card is open replaces it with one that lists both, and rings no second
/// `notify`.
#[test]
fn a_later_card_with_new_prs_replaces_the_open_one_quietly() {
    let (card, mut state, inbox) = carded();
    listed_too(&mut state, 3);
    let mut asked = state.clone();
    let step = crate::domain::review_start::card(&mut asked, &inbox, &now());
    assert_eq!(
        step,
        GateStep::Asked {
            id: qid("b1-2"),
            notify: false
        }
    );
    assert!(!asked.questions.contains_key(&card), "the open card goes");

    let patch = settle(&state, &inbox).unwrap();
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    let next = patch.state.unwrap();
    assert_eq!(open_cards(&next, &inbox), ["b1-2"]);
    assert_eq!(
        rows_of(&next, &qid("b1-2")),
        ["acme-api-1", "acme-api-2", "acme-api-3"]
    );
}

/// No token before Start: a review item connects no repository (no Setup read, no access read)
/// and clones nothing.
#[test]
fn no_setup_read_and_no_clone_before_start() {
    let (patch, state, inbox) = searched(vec![review_row("acme/api", 1)], false);
    assert!(!patch.work.iter().any(is_read_or_token), "{:?}", patch.work);
    assert!(
        !state
            .repos
            .contains_key(&RepoName::new("acme/api").unwrap())
    );
    let settled = settle(&state, &inbox).unwrap();
    assert!(
        !settled.work.iter().any(is_read_or_token),
        "{:?}",
        settled.work
    );
}

/// An engine restart reads the search again: an item never started still gets no read.
#[test]
fn a_restart_sends_no_read_for_an_unstarted_item() {
    let (_, state, inbox) = carded();
    let resumed = apply_at(
        &state,
        &inbox,
        &resumed(
            vec![review_row("acme/api", 1), review_row("acme/api", 2)],
            &[],
        ),
    );
    let work = resumed.map(|patch| patch.work).unwrap_or_default();
    assert!(!work.iter().any(is_read_or_token), "{work:?}");
}

/// The author asked again with no new commit: a new request round is a new row.
#[test]
fn a_new_request_with_no_new_commit_gets_a_row() {
    let mut state = started_with(ReviewEvent::Approve);
    assert_eq!(rows_now(&state), Vec::<String>::new());
    review_mut(&mut state, "acme-api-1").request = 1;
    assert_eq!(rows_now(&state), ["acme-api-1"]);
}

/// §7.1: after a change request a push alone waits on its author, not on the user.
#[test]
fn an_item_waiting_on_its_author_after_a_push_gets_no_row() {
    let mut state = started_with(ReviewEvent::RequestChanges);
    review_mut(&mut state, "acme-api-1").head = NEWER.to_owned();
    assert_eq!(rows_now(&state), Vec::<String>::new());
}

/// §5.6, §7.1: after a comment (or an approval) a new head is the user's to read again.
#[test]
fn a_new_head_after_a_comment_gets_a_row() {
    for event in [ReviewEvent::Comment, ReviewEvent::Approve] {
        let mut state = started_with(event);
        review_mut(&mut state, "acme-api-1").head = NEWER.to_owned();
        assert_eq!(rows_now(&state), ["acme-api-1"], "{event:?}");
    }
}

/// Start ties each listed item to its head, its request round and the card.
#[test]
fn start_stores_the_head_the_request_and_the_card() {
    let (card, mut state, inbox) = carded();
    review_mut(&mut state, "acme-api-1").request = 2;
    let (patch, _) = answered(&state, &inbox, &card, "Start", &[]);
    let next = patch.state.unwrap();
    let review = next.items[&item_id("acme-api-1")]
        .requested_review
        .as_ref()
        .unwrap();
    assert_eq!(
        review.started,
        Some(ReviewStart {
            head: HEAD.to_owned(),
            request: 2,
            card,
            at: now(),
            automatic: false,
            answered: false,
            kept: false,
            by_rule: false,
        })
    );
    assert!(crate::domain::review_start::opened(
        &next.items[&item_id("acme-api-1")]
    ));
}

/// Start keeps on each row the read its card's note counted, so the round's report shows the
/// counts the user saw before the press.
#[test]
fn start_keeps_the_read_the_note_counted() {
    let (card, mut state, inbox) = carded();
    review_mut(&mut state, "acme-api-1").read = Some(
        serde_json::from_value(json!({
            "head": HEAD, "summary": "A small change.", "risk": "low",
            "proposed": "approve", "at": NOW
        }))
        .unwrap(),
    );
    let (patch, _) = answered(&state, &inbox, &card, "Start", &[]);
    let next = patch.state.unwrap();
    let start = |item: &str| {
        let review = next.items[&item_id(item)]
            .requested_review
            .as_ref()
            .unwrap();
        let start = review.started.as_ref().unwrap();
        (start.kept, start.by_rule)
    };
    assert_eq!(start("acme-api-1"), (true, false));
    assert_eq!(start("acme-api-2"), (false, false));
}

/// The note counts the reads kept, the reads by rule and the quick reads to come.
#[test]
fn the_note_counts_kept_and_by_rule_reads() {
    let (_, state, _) = carded();
    let Question::Start { rows, .. } = &state.questions[&qid("b1-1")] else {
        panic!();
    };
    let many: Vec<_> = rows.iter().cycle().take(27).cloned().collect();
    assert_eq!(
        note(&many, 27, 3, 4),
        "27 new: 3 reads kept, 4 by rule, 20 quick reads"
    );
    assert_eq!(note(&rows[..1], 1, 1, 0), "1 new: 1 read kept");
    assert_eq!(note(&many, 1, 0, 0), "1 new, 26 waiting: 27 quick reads");
}

/// A Dependabot bump the change facts admit counts as a read by rule on the card, and nothing
/// is stored before Start.
#[test]
fn a_read_by_rule_is_not_stored_before_start() {
    let (_, mut state, inbox) = searched(
        vec![review_row("acme/api", 1), review_row("acme/api", 2)],
        true,
    );
    let review = review_mut(&mut state, "acme-api-1");
    review.author = "dependabot[bot]".to_owned();
    review.author_is_bot = true;
    review.changes = Some(ChangeFacts {
        head: HEAD.to_owned(),
        kind: ChangeKind::Bump,
        additions: 14,
        deletions: 0,
        files: 2,
        files_complete: true,
        bot_commits_only: true,
        major: Some(false),
        security: Some(false),
        bump_files: Some(crate::domain::change_facts::BumpFiles::ManifestAndLock),
        dev_dependencies: Some(false),
    });
    let next = settle(&state, &inbox).unwrap().state.unwrap();
    let Question::Start { note, .. } = &next.questions[&qid("b1-1")] else {
        panic!();
    };
    assert_eq!(note.as_deref(), Some("2 new: 1 by rule, 1 quick read"));
    for item in ["acme-api-1", "acme-api-2"] {
        assert_eq!(
            next.items[&item_id(item)]
                .requested_review
                .as_ref()
                .unwrap()
                .read,
            None
        );
    }
}

/// Each row says how Start reads its PR, by the rule the note counts with: a bot's bump the
/// change facts admit by rule, a read of the head kept, else a new quick read.
#[test]
fn each_row_says_how_start_reads_its_pr() {
    let (_, mut state, inbox) = searched(
        vec![
            review_row("acme/api", 1),
            review_row("acme/api", 2),
            review_row("acme/api", 3),
        ],
        true,
    );
    let review = review_mut(&mut state, "acme-api-1");
    review.author = "dependabot[bot]".to_owned();
    review.author_is_bot = true;
    review.changes = Some(ChangeFacts {
        head: HEAD.to_owned(),
        kind: ChangeKind::Bump,
        additions: 14,
        deletions: 0,
        files: 2,
        files_complete: true,
        bot_commits_only: true,
        major: Some(false),
        security: Some(false),
        bump_files: Some(crate::domain::change_facts::BumpFiles::ManifestAndLock),
        dev_dependencies: Some(false),
    });
    let by_rule = crate::domain::quick_read::by_rule(&state.items[&item_id("acme-api-1")], &now());
    review_mut(&mut state, "acme-api-3").read = by_rule;

    let next = settle(&state, &inbox).unwrap().state.unwrap();

    let Question::Start { rows, note, .. } = &next.questions[&qid("b1-1")] else {
        panic!();
    };
    let reads: Vec<_> = rows.iter().map(|row| row.read).collect();
    assert_eq!(
        reads,
        [
            Some(crate::domain::StartRead::ByRule),
            Some(crate::domain::StartRead::New),
            Some(crate::domain::StartRead::Kept),
        ]
    );
    assert_eq!(
        note.as_deref(),
        Some("3 new: 1 read kept, 1 by rule, 1 quick read")
    );
}

/// A sprint batch keeps today's rule: a later card's Not now leaves its rows out.
#[test]
fn a_sprint_batch_keeps_todays_not_now() {
    let (mut state, inbox) = past_gate();
    state.workspace.live_mut().unwrap().source = crate::domain::Source::Label {
        repo: "acme/demo".to_owned(),
        label: Some("sprint".to_owned()),
        milestone: None,
        search: None,
    };
    state.items.insert(
        item_id("acme-demo-18"),
        rated(
            crate::domain::carry::examples::item("acme/demo", 18, "todo"),
            "sonnet/high",
            "standard",
            Some("h18"),
        ),
    );
    state.items.get_mut(&item_id("acme-demo-18")).unwrap().batch = Some(first_batch());
    let asked = settle(&state, &inbox).unwrap();
    let card = asked.asked.first().cloned().unwrap();
    let state = asked.state.unwrap();

    let (patch, _) = answered(&state, &inbox, &card, "Not now", &[]);
    let note = patch.inbox.values().find_map(|doc| match doc {
        InboxDoc::Answer { note, .. } => note.clone(),
        _ => None,
    });
    assert_eq!(
        note.as_deref(),
        Some(crate::domain::start_card::LEFT_OUT_ALL)
    );
}

/// The search's 27 PRs ask no rate card: a review item is never rated.
#[test]
fn no_rate_card_for_27_review_items() {
    let rows = (1..=27).map(|n| review_row("acme/api", n)).collect();
    let (patch, state, inbox) = searched(rows, true);
    let settled = settle(&state, &inbox).unwrap();
    for patch in [&patch, &settled] {
        assert_eq!(rates(patch), Vec::<&str>::new());
        let state = patch.state.as_ref().unwrap();
        assert!(
            !state
                .questions
                .iter()
                .any(|(id, question)| crate::domain::start_card::is_rate_card(id, question)),
            "{:?}",
            state.questions.keys()
        );
    }
    let next = settled.state.unwrap();
    assert_eq!(rows_of(&next, &qid("b1-1")).len(), 27);
}

/// A review item that is not taken over starts no Worker, even one the dispatch would take.
#[test]
fn no_worker_starts_for_a_review_item() {
    let (card, state, inbox) = carded();
    let (patch, inbox) = answered(&state, &inbox, &card, "Start", &[]);
    assert_eq!(dispatches(&patch), Vec::<&str>::new());
    let mut next = patch.state.unwrap();
    let item = next.items.get_mut(&item_id("acme-api-1")).unwrap();
    item.class = Class::Todo;
    *item = rated(item.clone(), "sonnet/high", "standard", Some("h1"));
    let settled = settle(&next, &inbox).unwrap_or_default();
    assert_eq!(dispatches(&settled), Vec::<&str>::new());
}

/// The stored start cards of `state`, answered or open.
fn cards(state: &HudState) -> Vec<String> {
    state
        .questions
        .iter()
        .filter(|(id, question)| is_gate(id, question))
        .map(|(id, _)| id.to_string())
        .collect()
}

/// Fix round 1: the Reviews batch never ends, so an answered card that decides nothing more
/// goes. Its facts live on the items (`listed_at`, `started`); only the first Start's card
/// stays, which `start_card::passed` reads.
#[test]
fn answered_cards_go_but_the_first_start() {
    let (card, state, inbox) = carded();
    let (patch, inbox) = answered(&state, &inbox, &card, "Start", &[]);
    let mut state = patch.state.unwrap();
    listed_too(&mut state, 3);
    let asked = settle(&state, &inbox).unwrap();
    assert_eq!(asked.asked, [qid("b1-2")]);
    let state = asked.state.unwrap();
    let (patch, inbox) = answered(&state, &inbox, &qid("b1-2"), "Not now", &[]);
    let mut state = patch.state.unwrap_or(state);
    listed_too(&mut state, 4);

    let asked = settle(&state, &inbox).unwrap();
    assert_eq!(asked.asked, [qid("b1-3")]);
    let state = asked.state.unwrap();
    assert_eq!(cards(&state), ["b1-1", "b1-3"]);
    assert!(crate::domain::start_card::passed(&state, &inbox));
}

/// Fix round 1: a push to a PR an answered card listed asks no new card and rings nothing: it
/// waits for the next card.
#[test]
fn a_push_after_not_now_rings_no_card() {
    let (card, state, inbox) = carded();
    let (patch, inbox) = answered(&state, &inbox, &card, "Not now", &[]);
    let mut state = patch.state.unwrap_or(state);
    review_mut(&mut state, "acme-api-1").head = NEWER.to_owned();

    let settled = settle(&state, &inbox);
    let after = settled
        .as_ref()
        .and_then(|patch| patch.state.clone())
        .unwrap_or_else(|| state.clone());
    assert!(settled.is_none_or(|patch| patch.asked.is_empty()));
    assert_eq!(open_cards(&after, &inbox), Vec::<String>::new());
}

/// Fix round 1: a new request round is a new row: it asks a card again, and rings.
#[test]
fn a_new_request_after_not_now_rings() {
    let (card, state, inbox) = carded();
    let (patch, inbox) = answered(&state, &inbox, &card, "Not now", &[]);
    let mut state = patch.state.unwrap_or(state);
    review_mut(&mut state, "acme-api-1").request = 1;

    let asked = settle(&state, &inbox).unwrap();
    assert_eq!(asked.asked, [qid("b1-2")]);
}

/// Fix round 1: a push that gives a started PR a row while a card is open joins that card in
/// place (same id, no ring), and the note names it as waiting, not new.
#[test]
fn a_push_joins_the_open_card_in_place() {
    let (card, state, inbox) = carded();
    let (patch, inbox) = answered(&state, &inbox, &card, "Start", &[]);
    let mut state = patch.state.unwrap();
    listed_too(&mut state, 3);
    let state = settle(&state, &inbox).unwrap().state.unwrap();
    assert_eq!(rows_of(&state, &qid("b1-2")), ["acme-api-3"]);

    let mut state = state;
    let review = review_mut(&mut state, "acme-api-1");
    review.verdict = Some(SentVerdict {
        event: ReviewEvent::Comment,
        commit: HEAD.to_owned(),
        at: Some(now()),
        on_github: false,
    });
    review.head = NEWER.to_owned();
    let patch = settle(&state, &inbox).unwrap();
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    let next = patch.state.unwrap();
    assert_eq!(open_cards(&next, &inbox), ["b1-2"]);
    assert_eq!(rows_of(&next, &qid("b1-2")), ["acme-api-1", "acme-api-3"]);
    let Question::Start { note, .. } = &next.questions[&qid("b1-2")] else {
        panic!();
    };
    assert_eq!(note.as_deref(), Some("1 new, 1 waiting: 2 quick reads"));
}

/// Fix round 1: Start reads each row again; one that no longer waits on the user (back to
/// draft, ended, taken over since the ask) is neither started nor listed.
#[test]
fn start_skips_a_row_that_no_longer_waits() {
    let (card, mut state, inbox) = carded();
    review_mut(&mut state, "acme-api-2").draft = true;
    let (patch, _) = answered(&state, &inbox, &card, "Start", &[]);
    let next = patch.state.unwrap();
    let review = next.items[&item_id("acme-api-2")]
        .requested_review
        .as_ref()
        .unwrap();
    assert_eq!(review.started, None);
    assert_eq!(review.listed_at, None);
    assert!(
        next.items[&item_id("acme-api-1")]
            .requested_review
            .as_ref()
            .unwrap()
            .started
            .is_some()
    );
}

// Task 6b fix round 2: board R.2's head counts the new rows since the batch's last Start.

/// Each row says whether it is new on this card (no answered card listed it in its request
/// round), and a card before any Start names no time.
#[test]
fn each_row_says_whether_it_is_new_and_no_start_names_no_time() {
    let (card, state, _) = carded();
    let Question::Start { rows, since, .. } = &state.questions[&card] else {
        panic!();
    };
    assert_eq!(
        rows.iter().map(|row| row.new_row).collect::<Vec<_>>(),
        [true, true]
    );
    assert_eq!(since, &None);
}

/// After a Start, the next card marks only the PR no card listed as new, and names the time of
/// that Start.
#[test]
fn the_next_card_names_the_last_start_and_only_its_new_rows() {
    let (card, state, inbox) = carded();
    let (patch, inbox) = answered(&state, &inbox, &card, "Start", &["acme-api-2"]);
    let mut next = patch.state.unwrap();
    listed_too(&mut next, 3);

    let asked = settle(&next, &inbox).unwrap();

    let card = asked.asked.first().cloned().unwrap();
    let Question::Start { rows, since, .. } = &asked.state.as_ref().unwrap().questions[&card]
    else {
        panic!();
    };
    let new: Vec<(String, bool)> = rows
        .iter()
        .map(|row| (row.item.to_string(), row.new_row))
        .collect();
    assert_eq!(
        new,
        [
            ("acme-api-2".to_owned(), false),
            ("acme-api-3".to_owned(), true)
        ]
    );
    let started = next.items[&item_id("acme-api-1")]
        .requested_review
        .as_ref()
        .unwrap()
        .started
        .as_ref()
        .unwrap()
        .at
        .clone();
    assert_eq!(since.as_ref(), Some(&started));
}
