//! A batch's start card (board 4.4; user-flow P3 Task 4): the `start` Question `<batch id>-<k>`
//! that asks to start the batch's `todo` Items and to follow its in-review PRs, one row per Item
//! ([`StartRow`]). A store of schema 7 may still hold the old gate, a `confirm` `run-<k>` with
//! `items`, which is read and answered as before ([`said`]: Yes or No).
//!
//! The first card lists every `todo` Item and every followed PR's Item, and each Item another
//! open batch holds (§10 rule 8: listed with `inBatch`, never counted nor started). Start admits
//! its rows but the answer's `leftOut` (Start selected); its `rows` set each changed row's
//! `Item.startOn` (D14, taken in `answers`). A row of another person's issue names who has it
//! (`assignedTo`, issue #12), and the rate card counts such Items before any rating. Not now
//! starts nothing: the card is answered, the batch stays open with its Items `todo`, and no card
//! is asked again until the batch's `startAgain` ([`start_again`], Ruling R31). The old gate's No still closes the batch. No
//! card is empty and none starts work it did not name (Ruling R37, [`first_card`]): a `resume`
//! Item has a row, a `cherry-pick` one too when no followed PR's row names it, and an
//! `umbrella` (which starts no Worker) is admitted with no card.
//!
//! A loose Item held for the user's Yes (`Item.heldForYes`: "Hold for my Yes", or a close that
//! left it before it was started; D5, Rulings R12, R33) asks its own one-row card
//! `<item>-start-<k>` ([`loose_cards`], at each commit of the loose group); its Start clears the
//! hold (`answers`), its Not now keeps it and asks nothing again.
//!
//! A card is kept while it lists the same Items: its rows' live facts (the Tier, the machine,
//! [`StartRow::starts_now`], the usage note) are refreshed in place, so its id and `askedAt`
//! stay and an answer on its way still answers it. A card that lists other Items replaces the
//! open one, which is deleted, and raises no `notify`.
//!
//! Past the first Start, each Item is decided per card ([`admission`], Ruling 3B-P4). A Settled
//! with rows no answered card lists asks a later card ([`later_gate`]): the rated `todo` Items
//! when the batch's rule for new Items is `ask` (`Batch.newItems`) and every followed PR found
//! later (spec §7, whatever `newItems` says; the repository's `prGate` went in P4); its Start
//! admits its rows but the left-out ones, its Not now leaves them all out ([`LEFT_OUT_ALL`]),
//! and the batch goes on.
//!
//! The Reviews batch's card is `review_start`'s (Review desk Task 6a): [`gate`], [`later_gate`]
//! and [`admission`] hand it over, its Not now sets no [`declined`], and [`refresh`] leaves it.

use super::host::HostName;
use std::collections::{BTreeMap, BTreeSet};

use super::HudState;
use super::answers::{answers, asked_before_the_batch};
use super::asked::next_question_id;
use super::batch_view::was_started;
use super::board::CloneCandidate;
use super::carry::FROM_THE_HUD;
use super::dispatch::{self, DispatchFacts, RowWait};
use super::flow::{self, FlowId};
use super::follow;
use super::hold::answered;
use super::ids::{BatchId, InboxId, ItemId, QuestionId, RepoName, Timestamp};
use super::inbox::{InboxDoc, UsageRules};
use super::item::{Class, Item, has_live_worker};
use super::probe::{PrKey, followed_prs};
use super::question::{Question, StartAutomatic, StartRow, YesNo};
use super::repo_settings::bounds_of;
use super::routing::{LadderStep, clamp};
use super::worker::StartKind;
use super::workspace::NewItems;

/// The prefix of the live batch's start cards and of a request's "which repository?"
/// Question: its id (`run` for the batch a store of schema 7 held, `b<k>` for a new one); `run`
/// before any batch.
pub(super) fn gate_prefix(state: &HudState) -> String {
    state.workspace.last().map_or_else(
        || BatchId::MIGRATED.to_owned(),
        |batch| batch.id.to_string(),
    )
}

/// The old gate's evidence, as a test builds the gate a store of schema 7 may hold: what its
/// Yes and No did.
#[cfg(test)]
pub(crate) const GATE_EVIDENCE: &str = "Yes starts the Workers for this plan; No closes the batch.";

/// The old later gate's question (a store of schema 7 may hold one).
#[cfg(test)]
pub(crate) const LATER_GATE_QUESTION: &str = "Start and follow what came in since the last gate?";

/// The note of a later card's Not now (3B-U5): its rows stay out, the batch goes on.
pub(crate) const LEFT_OUT_ALL: &str = "left out; the batch goes on";

/// [`LEFT_OUT_ALL`] as a store of schema 7 noted it, which [`gate_answer`] still reads.
const LEFT_OUT_ALL_SCHEMA_7: &str = "left out; the Run goes on";

/// The `next` of an Item a start card still decides, past the first Start (the old gate's words,
/// as [`LEFT_OUT_ALL`]).
pub(crate) const WAITS_FOR_A_GATE: &str = "waits for the gate's Yes";

/// The `next` of a loose Item that waits for the user's Yes ("Hold for my Yes", or left by a
/// closed batch; its loose start card asks it, [`loose_cards`]).
pub(crate) const WAITS_FOR_YOUR_YES: &str = "waits for your Yes";

/// The `next` of an Item a start card's answer left out: out for this batch (the old gate's
/// words, as [`LEFT_OUT_ALL`]).
pub(crate) const LEFT_OUT: &str = "left out at the gate";

/// The flows a row's chip offers: the flows of `item`'s repository that `item` may take
/// (`flow::flow_refusal_for`), each id with its name.
fn flow_choices(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &Item,
) -> Vec<(FlowId, String)> {
    RepoName::new(item.repo.as_str()).map_or_else(
        |_| Vec::new(),
        |repo| {
            flow::flows_of(state, inbox, &repo)
                .flows
                .into_iter()
                .filter(|flow| flow::flow_refusal_for(item, &flow.id).is_none())
                .map(|flow| (flow.id, flow.name))
                .collect()
        },
    )
}

/// The answer word of a start card's Start.
pub(crate) const START: &str = "Start";

/// The answer word of a start card's Not now.
pub(crate) const NOT_NOW: &str = "Not now";

/// What [`gate`] or [`later_gate`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GateStep {
    /// The open card lists the same Items: it stays (its live facts refreshed in place).
    Kept,
    /// A new card is asked; `notify` when it replaced none.
    Asked {
        /// The new card's id.
        id: QuestionId,
        /// Whether it raises a `notify`: a card that replaced none.
        notify: bool,
    },
    /// The state has no batch, whose Question ids the card's id needs: nothing is asked.
    NoRun,
    /// A later card has no row to ask about: an open one is deleted, none is asked.
    NoRows,
}

/// Where an Item stands with the start cards past the first Start (Ruling 3B-P4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Admission {
    /// The batch acts on it.
    Admitted,
    /// A card not yet answered decides it: it waits ([`WAITS_FOR_A_GATE`]).
    WaitsForAGate,
    /// A card's answer left it out, for this batch ([`LEFT_OUT`]).
    LeftOut,
}

/// What a start card's answer says: Start or Not now (the old gate's Yes or No).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Said {
    /// Start (Yes): the rows start, but the left-out ones.
    Start,
    /// Not now (No).
    NotNow,
}

/// What the start card `question` reads `answer` as, trimmed, in any case: a `start` Question's
/// `Start` or `Not now` (and the old gate's `Yes` or `No`, the same press); an old gate's `Yes`
/// or `No`. None for any other text.
#[must_use]
pub(crate) fn said(question: &Question, answer: &str) -> Option<Said> {
    let words = answer.trim();
    let start = matches!(question, Question::Start { .. });
    if start && words.eq_ignore_ascii_case(START) {
        return Some(Said::Start);
    }
    if start && words.eq_ignore_ascii_case(NOT_NOW) {
        return Some(Said::NotNow);
    }
    match YesNo::read(words)? {
        YesNo::Yes => Some(Said::Start),
        YesNo::No => Some(Said::NotNow),
    }
}

/// The Items a start card decides: a `start` Question's rows in this batch (a row `inBatch`
/// another is listed, not decided: §10 rule 8); an old gate's `items`. `None` for an old gate an
/// older engine asked with no `items`: its Yes admits every Item.
#[must_use]
pub(crate) fn listed(question: &Question) -> Option<Vec<ItemId>> {
    match question {
        Question::Start { rows, .. } => Some(
            rows.iter()
                .filter(|row| row.in_batch.is_none())
                .map(|row| row.item.clone())
                .collect(),
        ),
        Question::Confirm { items, .. } => items.clone(),
        _ => Some(Vec::new()),
    }
}

/// What a card was answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GateAnswer<'a> {
    /// Start, keeping the rows `left_out` out.
    Yes {
        /// The answer's `leftOut`.
        left_out: &'a [ItemId],
    },
    /// Not now: the first card's starts nothing; a later card's leaves its rows out.
    No,
}

/// The answer the card (`id`, `question`) got: a taken, non-clarify `answer` doc to it as it was
/// asked reading Start with no note, or Not now with no note or [`LEFT_OUT_ALL`]. An answer taken
/// with another note (superseded, "answer Start or Not now") decided nothing; nor did an old
/// gate's No, taken with `answers::STOPPED_AT_GATE`: the batch it closed has no cards to read.
fn gate_answer<'a>(
    id: &QuestionId,
    question: &Question,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
) -> Option<GateAnswer<'a>> {
    inbox.values().find_map(|doc| {
        let InboxDoc::Answer {
            answer,
            clarify: false,
            left_out,
            done_at: Some(_),
            note,
            ..
        } = doc
        else {
            return None;
        };
        if !answers(doc, id, question) {
            return None;
        }
        match said(question, answer)? {
            Said::Start => note.is_none().then_some(GateAnswer::Yes { left_out }),
            Said::NotNow => note
                .as_deref()
                .is_none_or(|note| note == LEFT_OUT_ALL || note == LEFT_OUT_ALL_SCHEMA_7)
                .then_some(GateAnswer::No),
        }
    })
}

/// This batch's cards (`<batch>-<k>` not asked before it began), each with its answer, the
/// newest first: an Item two cards list is decided by the newer (a Not now, then a card the
/// user asked again).
fn run_gates<'a>(
    state: &'a HudState,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
) -> Vec<(&'a QuestionId, &'a Question, Option<GateAnswer<'a>>)> {
    let prefix = gate_prefix(state);
    let mut gates: Vec<_> = state
        .questions
        .iter()
        .filter(|(id, question)| is_gate(id, question) && !asked_before_the_batch(state, question))
        .map(|(id, question)| (id, question, gate_answer(id, question, inbox)))
        .collect();
    gates.sort_by_key(|(id, _, _)| std::cmp::Reverse(id.number_of(&prefix)));
    gates
}

/// The `<batch>-<k>` number of the card this batch's first Start answered: the lowest among its
/// cards answered Start. `None` before the first Start.
fn first_gate(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Option<u64> {
    let prefix = gate_prefix(state);
    run_gates(state, inbox)
        .into_iter()
        .filter(|(_, _, answer)| matches!(answer, Some(GateAnswer::Yes { .. })))
        .filter_map(|(id, _, _)| id.number_of(&prefix))
        .min()
}

/// This batch's answered cards but the one its first Start answered ([`first_gate`], which
/// [`passed`] reads).
pub(super) fn answered_but_the_first_start(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Vec<QuestionId> {
    let prefix = gate_prefix(state);
    let first = first_gate(state, inbox);
    run_gates(state, inbox)
        .into_iter()
        .filter(|(id, _, answer)| answer.is_some() && id.number_of(&prefix) != first)
        .map(|(id, _, _)| id.clone())
        .collect()
}

/// Whether the batch's newest card was answered Not now before any Start: no card is asked
/// again until the user asks it (Ruling 4a-1). Never the Reviews batch's.
fn declined(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> bool {
    // The Reviews batch: only a new row asks its card again (`review_start::card`).
    !super::review_start::is_reviews(state)
        && run_gates(state, inbox)
            .first()
            .is_some_and(|(_, _, answer)| matches!(answer, Some(GateAnswer::No)))
}

/// Where Item `id` stands with the cards (Ruling 3B-P4), in this order:
///
/// 1. the newest card this batch asked and answered that lists the Item: Start and not in its
///    `leftOut` is [`Admission::Admitted`]; Not now, or left out, [`Admission::LeftOut`];
/// 2. an old gate answered Yes with no `items` admits every Item no listing card names;
/// 3. before the first Start ([`passed`]) it waits: a new batch's board step adopts a live
///    Worker, whose `PR:` line lands past `beganAt`, and its read must not act (final review I1);
/// 4. the Item's own PR ([`follow::is_own`]): its Worker was admitted (I1); a cherry-pick Item
///    (`cherryPickOf` set, its merge was admitted): it has no PR yet while its start is held;
/// 5. a request Item (`source: "hud"`) is admitted;
/// 6. an Item whose Class follows a PR waits for a later card (spec §7, Ruling R1 of P4: the
///    repository's `prGate: auto` went); a `todo` or `resume` Item is admitted under the
///    batch's `newItems: start` (spec §5.4), else it waits for a later card;
/// 7. any other Class is past the cards: they decide only the Items they start and the followed
///    PRs.
///
/// An `umbrella` Item is admitted first, card or not: it starts no Worker (Ruling R37). A review
/// item of the Reviews batch is admitted while Start opened it at its head, else it waits
/// (`review_start::admission`): it is never left out.
#[must_use]
pub(crate) fn admission(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Admission {
    let Some(item) = state.items.get(id) else {
        return Admission::WaitsForAGate;
    };
    // An umbrella starts no Worker: no card names it, and none holds it (Ruling R37).
    if item.class == Class::Umbrella {
        return Admission::Admitted;
    }
    if let Some(admission) = super::review_start::admission(state, item) {
        return admission;
    }
    if is_loose(state) {
        return loose_admission(item);
    }
    let mut passed = false;
    let mut admits_every_item = false;
    for (_, question, answer) in run_gates(state, inbox) {
        let Some(answer) = answer else {
            continue;
        };
        match (listed(question), answer) {
            (None, GateAnswer::Yes { .. }) => admits_every_item = true,
            (Some(listed), GateAnswer::Yes { left_out }) if listed.contains(id) => {
                return if left_out.contains(id) {
                    Admission::LeftOut
                } else {
                    Admission::Admitted
                };
            }
            (Some(listed), GateAnswer::No) if listed.contains(id) => return Admission::LeftOut,
            _ => {}
        }
        passed |= matches!(answer, GateAnswer::Yes { .. });
    }
    if admits_every_item {
        return Admission::Admitted;
    }
    if !passed {
        return Admission::WaitsForAGate;
    }
    let began_at = state.workspace.began_at();
    if follow::is_own(item, began_at) || item.cherry_pick_of.is_some() {
        return Admission::Admitted;
    }
    if item.source == FROM_THE_HUD {
        return Admission::Admitted;
    }
    // A PR found after the first card always waits for a later card (spec §7, Ruling R1 of
    // P4): the repository's `prGate: auto` went, and the batch's rule for new Items is not
    // read for it.
    if item.class.follows_a_pr() {
        Admission::WaitsForAGate
    } else if matches!(item.class, Class::Todo | Class::Resume) {
        let start = state
            .workspace
            .live()
            .is_some_and(|batch| batch.new_items == NewItems::Start);
        if start {
            Admission::Admitted
        } else {
            Admission::WaitsForAGate
        }
    } else {
        Admission::Admitted
    }
}

/// Whether the batch acts on Item `id` ([`admission`] is [`Admission::Admitted`]).
#[must_use]
pub(crate) fn admits(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, id: &ItemId) -> bool {
    admission(state, inbox, id) == Admission::Admitted
}

/// The `next` of Item `id` while a card holds it, past the first Start: [`WAITS_FOR_A_GATE`]
/// or [`LEFT_OUT`]; none when it is admitted, and none before the first Start (the card's rows
/// say what waits then).
#[must_use]
pub(crate) fn held_by_the_gate(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Option<&'static str> {
    if !passed(state, inbox) {
        return None;
    }
    match admission(state, inbox, id) {
        Admission::Admitted => None,
        Admission::WaitsForAGate if is_loose(state) => Some(WAITS_FOR_YOUR_YES),
        Admission::WaitsForAGate => Some(WAITS_FOR_A_GATE),
        Admission::LeftOut => Some(LEFT_OUT),
    }
}

/// The followed PRs a card may list: those of Items whose Class follows a PR. Never a
/// batch-blocked Item's (Ruling 3B-P11: its PR is read, so a merge by hand ends it, but no card
/// decides it).
fn gated_prs(state: &HudState) -> BTreeMap<ItemId, PrKey> {
    followed_prs(state)
        .into_iter()
        .filter(|(id, _)| {
            state
                .items
                .get(id)
                .is_some_and(|item| item.class.follows_a_pr())
        })
        .collect()
}

/// Whether a start card names Item `id` (`item`) as a row its Start starts (Ruling R37): a
/// `todo` Item, a `resume` one (a hand-moved In Progress card) with no live Worker, and a
/// `cherry-pick` one with neither a live Worker nor a followed PR's row in `prs`. A followed
/// PR's row is `prs`' own; an `umbrella` starts no Worker and has none.
fn starts_by_its_row(id: &ItemId, item: &Item, prs: &BTreeMap<ItemId, PrKey>) -> bool {
    match item.class {
        Class::Todo => true,
        Class::Resume => !has_live_worker(item),
        Class::CherryPick => !prs.contains_key(id) && !has_live_worker(item),
        _ => false,
    }
}

/// What a card's rows read beyond the state and the inbox.
pub(crate) struct CardFacts<'a> {
    /// Each host's clones, the hosts in order: a row's machine is the first that holds its
    /// repository's clone, unless the user chose one (`Item.startOn`).
    pub clones: &'a [CloneCandidate],
    /// The dispatch's facts: a row [`StartRow::starts_now`] when the dispatch would start it
    /// now. None: no row starts now (a test of the rows alone).
    pub dispatch: Option<&'a DispatchFacts<'a>>,
    /// The whole state while the rules run on one batch's view: the title of an Item another
    /// batch holds. None: the state is the whole one.
    pub workspace: Option<&'a HudState>,
    /// The usage note under the rows (Task 7's rules): none when the week is far from them.
    pub note: Option<String>,
}

impl CardFacts<'_> {
    /// Facts with no clone, no dispatch and no note: every row names no machine and none starts
    /// now.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn none() -> CardFacts<'static> {
        CardFacts {
            clones: &[],
            dispatch: None,
            workspace: None,
            note: None,
        }
    }
}

/// The row of Item `id` (`item`): its Tier the one its first start would run on (the Tier the
/// user chose, `Item.startOn`, else the rating's, `dispatch::start_cell`), clamped to its
/// repository's bounds; its machine the one the user chose, else the dispatch's first free one,
/// else the first holding its clone;
/// its rating's size and risk; `questionFirst` while a rating Question of it has no answer;
/// `follows` its followed PR's number; `resumes` for a `resume` or `cherry-pick` Item (Start lets
/// it go on and starts no Worker, Ruling R37); `startsNow` when `starts` has it start, else
/// `waits` why it waits (Ruling R34) when `starts` says; `assignedTo` who has its issue when the
/// user is not among them (issue #12, `Item.assigned_to_others`).
fn row(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &Item),
    follows: Option<u32>,
    facts: &CardFacts<'_>,
    starts: &BTreeMap<ItemId, Result<Option<HostName>, RowWait>>,
) -> StartRow {
    let choice = item.start_on.clone().unwrap_or_default();
    let bounds = bounds_of(inbox, &item.repo);
    let tier = choice
        .tier
        .map(|chosen| clamp(chosen, &bounds).0)
        .or_else(|| dispatch::start_cell(item, &StartKind::First, &bounds));
    // The machine the user chose, else the one the dispatch would start it on now (its first
    // free one, P3 Task 7), else the first that holds its clone.
    let answer = starts.get(id).filter(|_| follows.is_none());
    let placed = answer.and_then(|answer| answer.clone().ok()).flatten();
    let host = choice.host.or(placed).or_else(|| {
        facts
            .clones
            .iter()
            .find(|clone| clone.repo.as_str() == item.repo)
            .map(|clone| clone.host.clone())
    });
    let signals = item
        .rating
        .as_ref()
        .and_then(|rating| rating.signals.as_ref());
    // Ruling R37: the dispatch starts only `todo` Items; these go on with no Worker started.
    let resumes = follows.is_none() && matches!(item.class, Class::Resume | Class::CherryPick);
    let answer = answer.filter(|_| !resumes);
    StartRow {
        item: id.clone(),
        title: item.title.clone(),
        flow: flow::named_flow(item),
        flows: flow_choices(state, inbox, item),
        tier,
        host,
        size: signals.map(|signals| signals.size),
        risk: signals.map(|signals| signals.risk),
        question_first: dispatch::waits_on_rating(state, inbox, id),
        in_batch: None,
        follows,
        resumes,
        starts_now: answer.is_some_and(Result::is_ok),
        waits: answer
            .and_then(|answer| answer.clone().err())
            .map(|row| row.wait),
        usage_above: answer
            .and_then(|answer| answer.clone().err())
            .and_then(|row| row.usage_above),
        assigned_to: item.assigned_to_others.clone(),
        review: false,
        read: None,
        new_row: false,
    }
}

/// The rows of a card over `todo` (the `todo` Items, in dispatch order) and `prs` (the followed
/// PRs' Items), then, on the first card, a row per Item another open batch holds (`elsewhere`:
/// listed with its batch's name, never counted nor started). `startsNow` is the dispatch's
/// answer with every row admitted (Ruling R22).
fn rows(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    todo: &[ItemId],
    prs: &BTreeMap<ItemId, PrKey>,
    elsewhere: bool,
    facts: &CardFacts<'_>,
) -> Vec<StartRow> {
    let decided: Vec<ItemId> = todo.iter().chain(prs.keys()).cloned().collect();
    let starts = facts
        .dispatch
        .map(|dispatch| dispatch::starts_now(state, inbox, &decided, dispatch))
        .unwrap_or_default();
    let of = |id: &ItemId, follows| {
        state
            .items
            .get(id)
            .map(|item| row(state, inbox, (id, item), follows, facts, &starts))
    };
    let mut rows: Vec<StartRow> = todo
        .iter()
        .filter_map(|id| of(id, None))
        .chain(prs.iter().filter_map(|(id, key)| of(id, Some(key.number))))
        .collect();
    if elsewhere && let Some(batch) = state.workspace.live() {
        rows.extend(batch.elsewhere.iter().map(|(id, name)| {
            let title = facts
                .workspace
                .unwrap_or(state)
                .items
                .get(id)
                .map_or_else(|| id.to_string(), |item| item.title.clone());
            StartRow {
                item: id.clone(),
                title,
                flow: FlowId::feature(),
                flows: Vec::new(),
                tier: None,
                host: None,
                size: None,
                risk: None,
                question_first: false,
                in_batch: Some(name.clone()),
                follows: None,
                resumes: false,
                starts_now: false,
                waits: None,
                usage_above: None,
                assigned_to: Vec::new(),
                review: false,
                read: None,
                new_row: false,
            }
        }));
    }
    rows
}

/// Whether the live batch's first Start was answered (D18): a card this batch asked (not one
/// `answers::asked_before_the_batch`) whose answer Jarvis took with no note. Derived from the
/// state and the inbox, as `park::parked` is. Stable across restarts: a taken doc cannot be
/// withdrawn (`InboxDoc::may_withdraw`), so the Start stays. Past it, [`admission`] decides each
/// Item.
#[must_use]
pub(crate) fn passed(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> bool {
    is_loose(state) || first_gate(state, inbox).is_some()
}

/// Whether `state` is the loose group's view (`batch_view`): it passes no batch's start card,
/// and each loose Item is admitted on its own ([`loose_admission`]).
#[must_use]
pub(crate) fn is_loose(state: &HudState) -> bool {
    state
        .workspace
        .live()
        .is_some_and(|batch| batch.id.is_loose())
}

/// Where Item `item` of the loose group stands: a started Item (`batch_view::was_started`: a
/// closed batch's running Item goes on as loose work, Ruling R16) is past the start: its PR and
/// its Worker are followed. One held for the user's Yes (`Item.heldForYes`: "Hold for my Yes",
/// or a closed batch left it before it was started, Rulings R12, R33) waits whatever its Class
/// (a PR the batch only followed is not read, merged or started before it), until its loose
/// start card's Start ([`loose_cards`]). Any other loose Item is admitted: a `todo` one starts
/// once rated (spec §6.2 step 3: "automatic for loose work"). A `todo` Item still in a batch
/// that ended waits.
fn loose_admission(item: &Item) -> Admission {
    if was_started(item) {
        return Admission::Admitted;
    }
    if item.held_for_yes || (item.class == Class::Todo && item.batch.is_some()) {
        return Admission::WaitsForAGate;
    }
    Admission::Admitted
}

/// Whether `question` is a batch's start card: a `start` Question of a batch, or the old gate
/// (a `confirm`), whose id is `<batch id>-<k>` (`run-<k>`, `b2-<k>`).
#[must_use]
pub(crate) fn is_gate(id: &QuestionId, question: &Question) -> bool {
    let kind = matches!(
        question,
        Question::Confirm { .. } | Question::Start { batch: Some(_), .. }
    );
    kind && id.as_str().rsplit_once('-').is_some_and(|(prefix, k)| {
        BatchId::is_batch_form(prefix)
            && !k.is_empty()
            && k.bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// Takes batch `batch`'s open cards out of `state`: its start cards and rate cards
/// (`<batch>-<k>`, `<batch>-rate-<k>`) no taken answer reads. A closed batch starts and rates
/// nothing, so its open card would ask the user what nobody acts on, and its rows would stay
/// START? in the HUD (P3 Task 19). An answered card stays: the report reads its decision.
pub(crate) fn drop_open_cards(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    batch: &BatchId,
) {
    let own = |id: &QuestionId| {
        id.as_str().rsplit_once('-').is_some_and(|(prefix, _)| {
            prefix.strip_suffix("-rate").unwrap_or(prefix) == batch.as_str()
        })
    };
    state.questions.retain(|id, question| {
        !((is_gate(id, question) || is_rate_card(id, question))
            && own(id)
            && !answered(id, question, inbox))
    });
}

/// The cards `state` holds that a new card replaces: every one but this batch's answered ones
/// (Ruling 3B-P6: an answered card decides its Items, and the first Start is what [`passed`]
/// reads; an older batch's card, answered or not, goes).
pub(super) fn replaceable_gates(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Vec<QuestionId> {
    state
        .questions
        .iter()
        .filter(|(id, question)| is_gate(id, question))
        .filter(|(id, question)| {
            asked_before_the_batch(state, question) || gate_answer(id, question, inbox).is_none()
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// What makes two cards the same card: the Items they list, each with its batch and PR.
fn same_rows(left: &[StartRow], right: &[StartRow]) -> bool {
    let key = |rows: &[StartRow]| -> Vec<(ItemId, Option<String>, Option<u32>)> {
        rows.iter()
            .map(|row| (row.item.clone(), row.in_batch.clone(), row.follows))
            .collect()
    };
    key(left) == key(right)
}

/// What a start card holds beside its rows: its note, and the Reviews start card's facts
/// (`automatic`, `since`), none on any other card.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct CardExtra {
    pub note: Option<String>,
    pub automatic: Option<StartAutomatic>,
    pub since: Option<Timestamp>,
}

impl CardExtra {
    /// A batch's card with `note` alone.
    pub(super) fn note(note: Option<String>) -> Self {
        Self {
            note,
            ..Self::default()
        }
    }
}

/// Asks the card of `rows` (and `extra`) in `state` at `now`. An open old gate (a `confirm` a
/// store of schema 7 held, not answered) is kept as it was asked. A replaceable card
/// ([`replaceable_gates`]) that lists the same Items ([`same_rows`]) is kept, its rows and note
/// refreshed in place (its id and `askedAt` stay). Otherwise a new `<batch>-<k>` `start`
/// Question (its id from `next_question_id`) replaces the replaceable ones, which are deleted.
/// Only an ask that replaces none raises `notify`. A state without a batch asks nothing.
pub(super) fn ask(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    rows: Vec<StartRow>,
    extra: CardExtra,
    now: &Timestamp,
) -> GateStep {
    let open = replaceable_gates(state, inbox);
    if open.iter().any(|id| {
        matches!(state.questions[id], Question::Confirm { .. })
            && !asked_before_the_batch(state, &state.questions[id])
    }) {
        return GateStep::Kept;
    }
    let same = open.iter().find(|id| {
        matches!(&state.questions[*id], Question::Start { rows: open_rows, .. } if same_rows(open_rows, &rows))
    });
    if let Some(same) = same.cloned() {
        if let Some(Question::Start {
            rows: open_rows,
            note: open_note,
            automatic: open_automatic,
            since: open_since,
            ..
        }) = state.questions.get_mut(&same)
        {
            *open_rows = rows;
            *open_note = extra.note;
            *open_automatic = extra.automatic;
            *open_since = extra.since;
        }
        return GateStep::Kept;
    }
    let prefix = gate_prefix(state);
    let HudState {
        workspace,
        questions,
        ..
    } = state;
    let Some(batch) = workspace.last().map(|batch| batch.id.clone()) else {
        return GateStep::NoRun;
    };
    let id = next_question_id(&prefix, workspace, questions, inbox);
    for replaced in &open {
        questions.remove(replaced);
    }
    questions.insert(
        id.clone(),
        Question::Start {
            batch: Some(batch),
            item: None,
            rows,
            note: extra.note,
            automatic: extra.automatic,
            since: extra.since,
            asked_at: now.clone(),
        },
    );
    GateStep::Asked {
        id,
        notify: open.is_empty(),
    }
}

/// Asks the batch's first start card in `state`, at `now`: one row per `todo` Item and per
/// followed PR's Item, then one per Item another open batch holds ([`rows`]); an open card that
/// lists the same Items is kept, refreshed in place; otherwise a new `<batch>-<k>` `start`
/// Question replaces the open one, which is deleted ([`ask`]). Only an ask that replaces none
/// raises `notify`. After a Not now nothing is asked ([`GateStep::Kept`]) until the user asks the
/// card again; a state without a batch asks nothing ([`GateStep::NoRun`]).
pub(crate) fn gate(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    facts: &CardFacts<'_>,
    now: &Timestamp,
) -> GateStep {
    if super::review_start::is_reviews(state) {
        return super::review_start::card(state, inbox, now);
    }
    if declined(state, inbox) {
        return GateStep::Kept;
    }
    first_card(state, inbox, facts, now)
}

/// The batch's first card over its current rows, whatever the newest card was answered: the
/// rows of [`gate`], one per Item a Start would start ([`starts_by_its_row`]: a `todo`, a
/// `resume` and a `cherry-pick` Item with no followed PR) and one per followed PR. No card is
/// empty and none starts work it did not name (Ruling R37): with no row to start or follow (a
/// row another batch holds counts for none), an open card is deleted ([`GateStep::NoRows`]),
/// and a later Item asks one as usual. An `umbrella` Item starts no Worker: it needs no card
/// ([`admission`]).
fn first_card(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    facts: &CardFacts<'_>,
    now: &Timestamp,
) -> GateStep {
    let prs = gated_prs(state);
    let todo: Vec<ItemId> = state
        .items
        .iter()
        .filter(|(id, item)| starts_by_its_row(id, item, &prs))
        .map(|(id, _)| id.clone())
        .collect();
    let rows = rows(state, inbox, &todo, &prs, true, facts);
    if rows.iter().all(|row| row.in_batch.is_some()) {
        let open: Vec<QuestionId> = replaceable_gates(state, inbox)
            .into_iter()
            .filter(|id| matches!(state.questions[id], Question::Start { .. }))
            .collect();
        for id in open {
            state.questions.remove(&id);
        }
        return GateStep::NoRows;
    }
    ask(state, inbox, rows, CardExtra::note(facts.note.clone()), now)
}

/// What a batch's `startAgain` asks (Ruling R31): after its first card was answered Not now
/// (and before any Start), a new card over the batch's current rows ([`first_card`]). `None`
/// when its newest card was not answered Not now, or past the first Start: nothing is asked.
pub(crate) fn start_again(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    facts: &CardFacts<'_>,
    now: &Timestamp,
) -> Option<GateStep> {
    if passed(state, inbox) || !declined(state, inbox) {
        return None;
    }
    Some(first_card(state, inbox, facts, now))
}

/// The id prefix of Item `item`'s loose start card: `<item>-start` (D5).
pub(crate) fn loose_prefix(item: &ItemId) -> String {
    format!("{item}-start")
}

/// Whether `question` is a loose Item's start card (D5): a `start` Question of no batch whose
/// id is `<item>-start-<k>`.
#[must_use]
pub(crate) fn is_loose_card(id: &QuestionId, question: &Question) -> bool {
    matches!(question, Question::Start { batch: None, item: Some(item), .. }
        if id.number_of(&loose_prefix(item)).is_some())
}

/// What the loose card (`id`, `question`) was answered, taken: Start, or Not now (a Start that
/// left its one row out is a Not now). None while it is open.
fn loose_answer(
    id: &QuestionId,
    question: &Question,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Option<Said> {
    match gate_answer(id, question, inbox)? {
        GateAnswer::Yes { left_out }
            if question.item().is_some_and(|item| left_out.contains(item)) =>
        {
            Some(Said::NotNow)
        }
        GateAnswer::Yes { .. } => Some(Said::Start),
        GateAnswer::No => Some(Said::NotNow),
    }
}

/// What [`loose_cards`] does for one Item.
enum LooseStep {
    /// Its open cards go: it does not wait for a card now.
    Drop(Vec<QuestionId>),
    /// Its open card's row and note are refreshed in place.
    Refresh(QuestionId, StartRow),
    /// A new card is asked.
    Ask(ItemId, StartRow),
}

/// The loose group's start cards (D5; Rulings R12, R33), in `state` (the loose group's view) at
/// `now`: each loose Item held for the user's Yes (`Item.heldForYes`), not started, not parked,
/// and ready (a rated `todo` or `resume` Item, a `cherry-pick` one, or one whose Class follows
/// a PR: its row names the PR; Ruling R37) asks
/// one `start` Question `<item>-start-<k>` with one row ([`StartRow`], as a batch card's) and the
/// usage note; an open one is refreshed in place (its id and `askedAt` stay). After a Not now
/// (its newest card answered so) nothing is asked again: the Item stays loose and held, until a
/// `retry` of it asks again ([`loose_card_again`], Ruling R35). An open
/// card of an Item that no longer waits (not held, started, parked, ended, not ready) is
/// deleted. The new cards' ids, each of which raises a `notify`.
pub(crate) fn loose_cards(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    parked: &BTreeSet<ItemId>,
    facts: &CardFacts<'_>,
    now: &Timestamp,
) -> Vec<QuestionId> {
    loose_cards_of(state, inbox, parked, facts, now, None)
}

/// What a `retry` of the loose Item `item` asks (Ruling R35): its card again under a new id
/// when its newest card was answered Not now (or none was asked yet) and it still waits for one
/// as [`loose_cards`] reads it. None when it asks none: its card is open, or it does not wait.
pub(crate) fn loose_card_again(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    parked: &BTreeSet<ItemId>,
    item: &ItemId,
    facts: &CardFacts<'_>,
    now: &Timestamp,
) -> Option<QuestionId> {
    loose_cards_of(state, inbox, parked, facts, now, Some(item))
        .into_iter()
        .next()
}

/// [`loose_cards`], of every loose Item; or, with `again`, of that one Item only, whose Not now
/// then asks its card again ([`loose_card_again`]).
fn loose_cards_of(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    parked: &BTreeSet<ItemId>,
    facts: &CardFacts<'_>,
    now: &Timestamp,
    again: Option<&ItemId>,
) -> Vec<QuestionId> {
    if !is_loose(state) {
        return Vec::new();
    }
    let prs = gated_prs(state);
    let mut steps = Vec::new();
    for (id, item) in &state.items {
        if again.is_some_and(|only| only != id) {
            continue;
        }
        let prefix = loose_prefix(id);
        let mut cards: Vec<(&QuestionId, Option<Said>)> = state
            .questions
            .iter()
            .filter(|(qid, question)| is_loose_card(qid, question) && question.item() == Some(id))
            .map(|(qid, question)| (qid, loose_answer(qid, question, inbox)))
            .collect();
        cards.sort_by_key(|(qid, _)| qid.number_of(&prefix));
        let ready = item.held_for_yes
            && item.batch.is_none()
            && !was_started(item)
            && !parked.contains(id)
            && ((starts_by_its_row(id, item, &prs)
                && (item.tier.is_some() || item.class == Class::CherryPick))
                || prs.contains_key(id));
        if !ready {
            let open: Vec<QuestionId> = cards
                .iter()
                .filter(|(_, answer)| answer.is_none())
                .map(|(qid, _)| (*qid).clone())
                .collect();
            if !open.is_empty() {
                steps.push(LooseStep::Drop(open));
            }
            continue;
        }
        let newest = cards.last();
        // An open card an answer asked again under a new id goes: the newest one asks.
        let older: Vec<QuestionId> = cards
            .iter()
            .rev()
            .skip(1)
            .filter(|(_, answer)| answer.is_none())
            .map(|(qid, _)| (*qid).clone())
            .collect();
        if !older.is_empty() {
            steps.push(LooseStep::Drop(older));
        }
        if again.is_none() && matches!(newest, Some((_, Some(Said::NotNow)))) {
            continue;
        }
        let starts = facts
            .dispatch
            .map(|dispatch| dispatch::starts_now(state, inbox, std::slice::from_ref(id), dispatch))
            .unwrap_or_default();
        let follows = prs.get(id).map(|key| key.number);
        let row = row(state, inbox, (id, item), follows, facts, &starts);
        steps.push(match newest {
            Some((open, None)) => LooseStep::Refresh((*open).clone(), row),
            _ => LooseStep::Ask(id.clone(), row),
        });
    }
    let mut asked = Vec::new();
    for step in steps {
        match step {
            LooseStep::Drop(open) => {
                for id in open {
                    state.questions.remove(&id);
                }
            }
            LooseStep::Refresh(id, fresh) => {
                if let Some(Question::Start { rows, note, .. }) = state.questions.get_mut(&id) {
                    *rows = vec![fresh];
                    note.clone_from(&facts.note);
                }
            }
            LooseStep::Ask(item, row) => {
                let HudState {
                    workspace,
                    questions,
                    ..
                } = state;
                let id = next_question_id(&loose_prefix(&item), workspace, questions, inbox);
                questions.insert(
                    id.clone(),
                    Question::Start {
                        batch: None,
                        item: Some(item),
                        rows: vec![row],
                        note: facts.note.clone(),
                        automatic: None,
                        since: None,
                        asked_at: now.clone(),
                    },
                );
                asked.push(id);
            }
        }
    }
    asked
}

/// Asks a later card in `state`, at `now`, past the first Start (Ruling 3B-P6): its rows are
/// the rated, unparked Items a Start would start ([`starts_by_its_row`]: `todo`, `resume`) with
/// no live Worker (under the batch's `newItems: ask`) and every followed PR's Item no answered
/// card lists ([`held_by_the_gate`] reads [`WAITS_FOR_A_GATE`]). A card that replaced none raises
/// `notify`; with no row, an open later card is deleted ([`GateStep::NoRows`]).
///
/// First, an answered later card whose Items are all `done`, `skipped` or gone, and whose
/// left-out Items are all gone, is deleted: it decides nothing any more, so the state stays
/// bounded (the first card stays, [`passed`] reads it). Before the first Start nothing is asked
/// ([`GateStep::Kept`]).
pub(crate) fn later_gate(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    parked: &BTreeSet<ItemId>,
    facts: &CardFacts<'_>,
    now: &Timestamp,
) -> GateStep {
    if super::review_start::is_reviews(state) {
        return super::review_start::card(state, inbox, now);
    }
    let Some(first) = first_gate(state, inbox) else {
        return GateStep::Kept;
    };
    let prefix = gate_prefix(state);
    let ended: Vec<QuestionId> = run_gates(state, inbox)
        .into_iter()
        .filter(|(id, _, answer)| {
            answer.is_some() && id.number_of(&prefix).is_some_and(|number| number > first)
        })
        .filter(|(_, question, answer)| match (listed(question), answer) {
            (Some(items), Some(answer)) => items.iter().all(|item| {
                // A left-out Item is out while it exists, whatever its Class (a merge by
                // hand makes it `done`): the card that left it out stays with it.
                let left_out = match answer {
                    GateAnswer::Yes { left_out } => left_out.contains(item),
                    GateAnswer::No => true,
                };
                state.items.get(item).is_none_or(|item| {
                    !left_out && matches!(item.class, Class::Done | Class::Skipped)
                })
            }),
            _ => false,
        })
        .map(|(id, _, _)| id.clone())
        .collect();
    for gone in &ended {
        state.questions.remove(gone);
    }
    let waits = |id: &ItemId| held_by_the_gate(state, inbox, id) == Some(WAITS_FOR_A_GATE);
    let followed = gated_prs(state);
    let todo: Vec<ItemId> = state
        .items
        .iter()
        .filter(|(id, item)| {
            starts_by_its_row(id, item, &followed)
                && item.tier.is_some()
                && !parked.contains(*id)
                && !has_live_worker(item)
                && waits(id)
        })
        .map(|(id, _)| id.clone())
        .collect();
    let prs: BTreeMap<ItemId, PrKey> = gated_prs(state)
        .into_iter()
        .filter(|(id, _)| waits(id))
        .collect();
    if todo.is_empty() && prs.is_empty() {
        for open in replaceable_gates(state, inbox) {
            state.questions.remove(&open);
        }
        return GateStep::NoRows;
    }
    let rows = rows(state, inbox, &todo, &prs, false, facts);
    ask(state, inbox, rows, CardExtra::note(facts.note.clone()), now)
}

/// The open start card of the batch `state` views, refreshed (its rows' Tier, machine and
/// [`StartRow::starts_now`], and its note) after a commit that can change them: an answer, a
/// Worker that ended, a rating. Its Items, id and `askedAt` stay; an old gate is left as it is.
pub(crate) fn refresh(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    facts: &CardFacts<'_>,
) {
    // The Reviews card's rows have no live facts; its Settled refreshes it.
    if super::review_start::is_reviews(state) {
        return;
    }
    let open: Vec<QuestionId> = replaceable_gates(state, inbox)
        .into_iter()
        .filter(|id| !asked_before_the_batch(state, &state.questions[id]))
        .collect();
    for id in open {
        let Some(Question::Start { rows: open, .. }) = state.questions.get(&id) else {
            continue;
        };
        let todo: Vec<ItemId> = open
            .iter()
            .filter(|row| row.in_batch.is_none() && row.follows.is_none())
            .map(|row| row.item.clone())
            .collect();
        let prs: BTreeMap<ItemId, PrKey> = gated_prs(state)
            .into_iter()
            .filter(|(item, _)| {
                open.iter()
                    .any(|row| row.item == *item && row.follows.is_some())
            })
            .collect();
        let elsewhere = open.iter().any(|row| row.in_batch.is_some());
        let mut fresh = rows(state, inbox, &todo, &prs, elsewhere, facts);
        // Rows the state no longer holds as they were listed stay as they were: the card lists
        // the same Items until a Settled asks it again.
        if !same_rows(open, &fresh) {
            fresh = open
                .iter()
                .map(|was| {
                    fresh
                        .iter()
                        .find(|now| now.item == was.item && now.in_batch == was.in_batch)
                        .cloned()
                        .unwrap_or_else(|| StartRow {
                            starts_now: false,
                            waits: None,
                            usage_above: None,
                            ..was.clone()
                        })
                })
                .collect();
        }
        if let Some(Question::Start { rows, note, .. }) = state.questions.get_mut(&id) {
            *rows = fresh;
            note.clone_from(&facts.note);
        }
    }
}

/// How near a usage rule's threshold the week must be for the start card to say so: within this
/// many points below it, or above it.
const NOTE_WITHIN: f64 = 10.0;

/// The start card's usage note (spec §5.4: "the usage window is nearly full: the start card says
/// so"): "The week is at <p> %. Starts above <t> % ask first." when the last reading of the week
/// (`workspace.usage`) is within [`NOTE_WITHIN`] points of the ask rule's threshold, or above it;
/// none with no reading, the rule off, or the week far from it.
#[must_use]
pub(crate) fn usage_note(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Option<String> {
    let threshold = UsageRules::of_inbox(inbox).ask_above?;
    let week = state
        .workspace
        .usage
        .as_ref()?
        .seven_day
        .as_ref()?
        .used_percentage
        .as_f64()?;
    (week + NOTE_WITHIN >= f64::from(threshold)).then(|| {
        format!(
            "The week is at {} %. Starts above {threshold} % ask first.",
            week.round()
        )
    })
}

/// An old rate card's answer that rates every Item (before issue #13), read as [`RATE_ALL`].
pub(crate) const RATE: &str = "Rate";

/// The rate card's answer that rates every Item, in waves (issue #13, `rating_pace`).
pub(crate) const RATE_ALL: &str = "Rate all";

/// What a rate card's answer rates (issue #13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RateAnswer {
    /// "Rate all" (an old card's "Rate"): every Item, in waves.
    All,
    /// "Rate <n>": just in time, at most `n` Items rated and not started.
    Ahead(u16),
}

impl RateAnswer {
    /// The rate card's answer `answer` reads (case and the spaces round it aside): "Rate all"
    /// or "Rate", or "Rate <n>" with `n` at least 1; none for any other text.
    #[must_use]
    pub(crate) fn of(answer: &str) -> Option<Self> {
        let words = answer.trim();
        if words.eq_ignore_ascii_case(RATE_ALL) || words.eq_ignore_ascii_case(RATE) {
            return Some(Self::All);
        }
        let (rate, n) = words.split_once(' ')?;
        let n: u16 = n.trim().parse().ok().filter(|n| *n > 0)?;
        rate.eq_ignore_ascii_case(RATE).then_some(Self::Ahead(n))
    }

    /// The rate card's bound it sets (`RatePace::ahead`): none for [`Self::All`].
    #[must_use]
    pub(crate) fn ahead(self) -> Option<u16> {
        match self {
            Self::All => None,
            Self::Ahead(n) => Some(n),
        }
    }
}

/// The rate card's why: how many Questions its Items can ask and what "Rate <first>" does
/// (issue #13), how many of its Items are other people's issues (their assignees do not hold
/// the user; issue #12), then the cost: "This can ask up to <4 n> Questions. Rate <k> rates the
/// first <k> and the next ones as these start. <n> of them are assigned to other people.
/// Each rating is one paid call. Not now closes the batch."; no count of other people's when
/// none is.
fn rate_evidence(items: usize, first: u16, others: usize) -> String {
    const COST: &str = "Each rating is one paid call. Not now closes the batch.";
    let asks = format!(
        "This can ask up to {} Questions. Rate {first} rates the first {first} and the next \
         ones as these start.",
        items.saturating_mul(super::rating::MAX_QUESTIONS)
    );
    match others {
        0 => format!("{asks} {COST}"),
        1 => format!("{asks} 1 of them is assigned to other people. {COST}"),
        n => format!("{asks} {n} of them are assigned to other people. {COST}"),
    }
}

/// The prefix of the live batch's rate cards: `<batch>-rate`.
fn rate_prefix(state: &HudState) -> String {
    format!("{}-rate", gate_prefix(state))
}

/// Whether `question` is a batch's rate card: a `confirm` `<batch id>-rate-<k>`.
#[must_use]
pub(crate) fn is_rate_card(id: &QuestionId, question: &Question) -> bool {
    matches!(question, Question::Confirm { .. })
        && id.as_str().rsplit_once('-').is_some_and(|(prefix, k)| {
            prefix
                .strip_suffix("-rate")
                .is_some_and(BatchId::is_batch_form)
                && !k.is_empty()
                && k.bytes().all(|byte| byte.is_ascii_digit())
        })
}

/// Whether the live batch's ratings wait for its rate card: a rate card it asked (not before it
/// began) that no taken answer reads Rate.
#[must_use]
pub(crate) fn rating_held(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> bool {
    let mut cards = state
        .questions
        .iter()
        .filter(|(id, question)| is_rate_card(id, question))
        .filter(|(id, _)| id.as_str().starts_with(&format!("{}-", rate_prefix(state))))
        .filter(|(_, question)| !asked_before_the_batch(state, question))
        .peekable();
    cards.peek().is_some()
        && !cards.any(|(id, question)| {
            inbox.values().any(|doc| {
                matches!(doc, InboxDoc::Answer { answer, done_at: Some(_), note: None, .. }
                    if answers(doc, id, question) && RateAnswer::of(answer).is_some())
            })
        })
}

/// The groups of `state` whose ratings wait for their rate card ([`rating_held`] on each
/// open batch's view): no rating of theirs is in flight (Ruling R48).
#[must_use]
pub(crate) fn rate_cards_waiting(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Vec<super::batch_view::Focus> {
    use super::batch_view::{Focus, foci, view};
    foci(state)
        .into_iter()
        .filter(|focus| matches!(focus, Focus::Batch(_)))
        .filter(|focus| rating_held(&view(state, focus), inbox))
        .collect()
}

/// Asks the live batch's rate card in `state` at `now` when it would rate more Items (`count`)
/// than the user's `rateAskAbove` (`inbox::rate_ask_above`: spec §5.4, "the number is a
/// setting"; 10 by default) and no rate card of it was asked yet: a `confirm`
/// `<batch>-rate-<k>` "Rate these <n> Items?", "Rate <rateAskAbove>", "Rate all" or "Not now"
/// (issue #13), listing the Items (`items`); its why says how many Questions they can ask and
/// counts the Items that are other people's issues ([`rate_evidence`], issue #12).
/// Its id, or none.
pub(crate) fn ask_rate(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    items: &[ItemId],
    now: &Timestamp,
) -> Option<QuestionId> {
    // The loose group rates as its Items come: it asks no rate card.
    let first = super::inbox::rate_ask_above(inbox);
    let above = usize::from(first);
    if items.len() <= above || state.workspace.live().is_none() || is_loose(state) {
        return None;
    }
    let prefix = rate_prefix(state);
    let asked = state.questions.iter().any(|(id, question)| {
        is_rate_card(id, question)
            && id.as_str().starts_with(&format!("{prefix}-"))
            && !asked_before_the_batch(state, question)
    });
    if asked {
        return None;
    }
    let others = items
        .iter()
        .filter(|id| {
            state
                .items
                .get(*id)
                .is_some_and(|item| !item.assigned_to_others.is_empty())
        })
        .count();
    let HudState {
        workspace,
        questions,
        ..
    } = state;
    let id = next_question_id(&prefix, workspace, questions, inbox);
    questions.insert(
        id.clone(),
        Question::Confirm {
            item: None,
            repo: Some(String::new()),
            question: format!("Rate these {} Items?", items.len()),
            recommended: None,
            why: None,
            evidence: rate_evidence(items.len(), first, others),
            options: vec![
                format!("{RATE} {first}"),
                RATE_ALL.to_owned(),
                NOT_NOW.to_owned(),
            ],
            draft: None,
            items: Some(items.to_vec()),
            window: None,
            asked_at: now.clone(),
        },
    );
    Some(id)
}

/// Why an `answer` doc to a start card `state` holds is refused (D14; `invalid`, before it is
/// stored): one line per changed row (`rows`) whose Tier is no ladder step or is outside its
/// repository's lowest and highest model, "<item>: <tier> is outside <repo>'s models (<floor>
/// to <ceiling>)", and one per row whose machine holds no clone of its repository (`clones`),
/// "<item>: <host> holds no clone of <repo>", a row's Tier line before its machine line. Only the
/// rows a Start would set count: a row the card does not list, or one the answer leaves out,
/// refuses nothing. None for another doc or Question, and for rows that fit. A remote device may send `rows` (§10
/// rule 7: a choice for one Item, not a machine or limit change); the same check applies.
#[must_use]
pub(crate) fn rows_refusal(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    clones: &[CloneCandidate],
    doc: &InboxDoc,
) -> Option<String> {
    let InboxDoc::Answer {
        question,
        rows,
        left_out,
        ..
    } = doc
    else {
        return None;
    };
    let Some(card @ Question::Start { .. }) = state.questions.get(question) else {
        return None;
    };
    // The rows a Start would set (`answers::chosen_rows`): listed by the card and kept.
    let listed = listed(card).unwrap_or_default();
    let reasons: Vec<String> = rows
        .iter()
        .filter(|row| listed.contains(&row.item) && !left_out.contains(&row.item))
        .flat_map(|row| {
            let repo = state
                .items
                .get(&row.item)
                .map(|item| item.repo.clone())
                .unwrap_or_default();
            let bounds = bounds_of(inbox, &repo);
            let tier = row
                .tier
                .filter(|tier| {
                    LadderStep::try_from(*tier).map_or(true, |step| {
                        step < bounds.floor() || step > bounds.ceiling()
                    })
                })
                .map(|tier| {
                    format!(
                        "{}: {tier} is outside {repo}'s models ({} to {})",
                        row.item,
                        bounds.floor(),
                        bounds.ceiling()
                    )
                });
            let host = row
                .host
                .as_ref()
                .filter(|host| {
                    !clones
                        .iter()
                        .any(|clone| clone.host == **host && clone.repo.as_str() == repo)
                })
                .map(|host| format!("{}: {host} holds no clone of {repo}", row.item));
            // P4 Task 6: the flow chip offers the repository's flows only, and of them the ones
            // the row's Item may take (the Review desk: a review item the Review request flow
            // alone, any other Item never it).
            let flow = row.flow.as_ref().and_then(|flow| {
                let why = if super::flow::has_flow(state, inbox, &repo, flow) {
                    state
                        .items
                        .get(&row.item)
                        .and_then(|item| super::flow::flow_refusal_for(item, flow))?
                        .to_owned()
                } else {
                    super::flow::no_flow(&repo, flow)
                };
                Some(format!("{}: {why}", row.item))
            });
            tier.into_iter().chain(host).chain(flow)
        })
        .collect();
    (!reasons.is_empty()).then(|| reasons.join("\n"))
}

/// P3 Task 4a: a batch's start card (board 4.4) and its rows.
#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::{CardFacts, GateStep, Said, gate, is_gate, listed, refresh, said};
    use crate::domain::board::CloneCandidate;
    use crate::domain::carry::examples::{item, question, rated, state};
    use crate::domain::examples::{at, item_id, put_batch};
    use crate::domain::item::Pr;
    use crate::domain::question::Question;
    use crate::domain::{
        HostName, HudState, InboxDoc, InboxId, Item, QuestionId, RepoName, StartRow, Timestamp,
    };

    fn now() -> Timestamp {
        at("2026-11-01T12:00:00.000Z")
    }

    fn todo(n: u32) -> Item {
        let mut todo = rated(
            item("acme/demo", n, "todo"),
            "sonnet/high",
            "standard",
            None,
        );
        if let Some(rating) = todo.rating.as_mut() {
            rating.signals = serde_json::from_value(json!({
                "size": "few", "clarity": "named", "novelty": "extend", "risk": "data",
                "tests": "present"
            }))
            .unwrap();
        }
        todo
    }

    /// acme/demo#7 rated, #9 unrated, #21 in review with PR #31, under batch `run` whose source
    /// also names acme/demo#40, which batch "Sprint 11" holds.
    fn batch() -> HudState {
        let mut review = item("acme/demo", 21, "in-review");
        review.pr = Some(Pr::opened(31));
        let mut state = state(
            vec![
                ("acme-demo-7", todo(7)),
                ("acme-demo-9", item("acme/demo", 9, "todo")),
                ("acme-demo-21", review),
            ],
            vec![],
        );
        put_batch(&mut state)
            .elsewhere
            .insert(item_id("acme-demo-40"), "Sprint 11".to_owned());
        state
    }

    fn clones() -> Vec<CloneCandidate> {
        ["Laptop", "Desktop"]
            .into_iter()
            .map(|host| CloneCandidate {
                repo: RepoName::new("acme/demo").unwrap(),
                folder: "demo".to_owned(),
                host: HostName::new(host).unwrap(),
            })
            .collect()
    }

    fn rows_of(state: &HudState, id: &QuestionId) -> Vec<StartRow> {
        match &state.questions[id] {
            Question::Start { rows, .. } => rows.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// Issue #12: a row of another person's issue names who has it; a row of the user's own
    /// (or nobody's) names no one.
    #[test]
    fn a_row_names_who_has_another_persons_issue() {
        let mut state = batch();
        state
            .items
            .get_mut(&item_id("acme-demo-7"))
            .unwrap()
            .assigned_to_others = vec!["ann".to_owned()];
        let GateStep::Asked { id, .. } =
            gate(&mut state, &BTreeMap::new(), &CardFacts::none(), &now())
        else {
            panic!("no card");
        };
        let assigned: Vec<(String, Vec<String>)> = rows_of(&state, &id)
            .into_iter()
            .map(|row| (row.item.to_string(), row.assigned_to))
            .collect();

        assert!(
            assigned.contains(&("acme-demo-7".to_owned(), vec!["ann".to_owned()])),
            "{assigned:?}"
        );
        assert!(
            assigned.contains(&("acme-demo-9".to_owned(), Vec::new())),
            "{assigned:?}"
        );
    }

    /// Board 4.4: one card, `<batch>-<k>`, a `start` Question of the batch with no Item; one
    /// row per `todo` Item and followed PR, each with the Feature flow (D11), the Tier its start
    /// would run on, the first machine holding its clone, its size and risk; the followed PR's
    /// row names its PR; an Item another batch holds is listed with that batch's name and not
    /// counted (§10 rule 8): "Start these 3 Items?".
    #[test]
    fn a_batch_asks_one_start_card_with_a_row_per_item() {
        let mut state = batch();
        let clones = clones();
        let facts = CardFacts {
            clones: &clones,
            ..CardFacts::none()
        };
        let step = gate(&mut state, &BTreeMap::new(), &facts, &now());
        let GateStep::Asked { id, notify: true } = step else {
            panic!("{step:?}");
        };
        assert_eq!(id.as_str(), "run-1");
        let asked = &state.questions[&id];
        assert!(is_gate(&id, asked));
        let Question::Start {
            batch,
            item,
            note,
            asked_at,
            ..
        } = asked
        else {
            panic!("{asked:?}");
        };
        assert_eq!(
            batch.as_ref().map(crate::domain::BatchId::as_str),
            Some("run")
        );
        assert_eq!((item, note, asked_at), (&None, &None, &now()));
        assert_eq!(asked.text(), "Start these 3 Items?");
        let rows = rows_of(&state, &id);
        let wire: Vec<serde_json::Value> = rows
            .iter()
            .map(|row| serde_json::to_value(row).unwrap())
            .collect();
        assert_eq!(
            wire[0],
            json!({"item": "acme-demo-7", "title": "Issue 7", "flow": "feature",
                "flows": [["feature", "Feature"], ["quick-fix", "Quick fix"],
                    ["quick-task", "Quick task"], ["research", "Research"],
                    ["brainstorm", "Brainstorm"]],
                "tier": "c2/high", "host": "Laptop", "size": "few", "risk": "data",
                "questionFirst": false, "inBatch": null, "follows": null, "resumes": false,
                "startsNow": false})
        );
        assert_eq!(
            (&wire[1]["item"], &wire[1]["tier"], &wire[1]["size"]),
            (&json!("acme-demo-9"), &json!(null), &json!(null)),
            "an unrated Item has no Tier yet"
        );
        assert_eq!(
            (&wire[2]["item"], &wire[2]["follows"], &wire[2]["startsNow"]),
            (&json!("acme-demo-21"), &json!(31), &json!(false))
        );
        assert_eq!(
            (&wire[3]["item"], &wire[3]["inBatch"], &wire[3]["title"]),
            (
                &json!("acme-demo-40"),
                &json!("Sprint 11"),
                &json!("acme-demo-40")
            )
        );
        assert_eq!(
            listed(asked).unwrap(),
            [
                item_id("acme-demo-7"),
                item_id("acme-demo-9"),
                item_id("acme-demo-21")
            ],
            "the row in another batch is not decided here"
        );
    }

    /// D14: a row's chips read the Item's `startOn` first: its Tier (clamped to the bounds) and
    /// its machine.
    #[test]
    fn a_rows_chips_read_the_items_start_on_first() {
        let mut state = batch();
        state
            .items
            .get_mut(&item_id("acme-demo-7"))
            .unwrap()
            .start_on = Some(crate::domain::StartChoice {
            tier: Some("c3/high".parse().unwrap()),
            host: Some(HostName::new("Desktop").unwrap()),
        });
        let clones = clones();
        let facts = CardFacts {
            clones: &clones,
            ..CardFacts::none()
        };
        gate(&mut state, &BTreeMap::new(), &facts, &now());
        let row = &rows_of(&state, &QuestionId::new("run-1").unwrap())[0];
        assert_eq!(
            (
                row.tier.map(|tier| tier.to_string()),
                row.host.as_ref().map(HostName::as_str)
            ),
            (Some("c3/high".to_owned()), Some("Desktop"))
        );
    }

    /// Board 4.4: a row whose rating asks a Question first says so.
    #[test]
    fn an_open_rating_question_marks_its_row() {
        let mut state = batch();
        state.questions.insert(
            QuestionId::new("acme-demo-7-1").unwrap(),
            question(Some("acme-demo-7")),
        );
        gate(&mut state, &BTreeMap::new(), &CardFacts::none(), &now());
        let rows = rows_of(&state, &QuestionId::new("run-1").unwrap());
        assert!(rows[0].question_first, "{rows:?}");
        assert!(!rows[1].question_first);
    }

    /// A card that lists the same Items is kept: its live facts change in place, its id and
    /// `askedAt` stay, and it rings no second time; a card over other Items replaces it with no
    /// `notify`.
    #[test]
    fn a_card_over_the_same_items_is_kept_with_its_facts_refreshed() {
        let mut state = batch();
        gate(&mut state, &BTreeMap::new(), &CardFacts::none(), &now());
        let id = QuestionId::new("run-1").unwrap();
        let clones = clones();
        let facts = CardFacts {
            clones: &clones,
            note: Some("The week is at 72 %. Starts above 80 % ask first.".to_owned()),
            ..CardFacts::none()
        };
        let later = at("2026-11-01T12:05:00.000Z");
        assert_eq!(
            gate(&mut state, &BTreeMap::new(), &facts, &later),
            GateStep::Kept
        );
        let Question::Start {
            rows,
            note,
            asked_at,
            ..
        } = &state.questions[&id]
        else {
            panic!()
        };
        assert_eq!(asked_at, &now(), "the id and askedAt stay");
        assert_eq!(rows[0].host.as_ref().map(HostName::as_str), Some("Laptop"));
        assert!(note.is_some());

        // `refresh` changes the facts, never the Items.
        let mut gone = state.clone();
        gone.items.shift_remove(&item_id("acme-demo-9"));
        refresh(&mut gone, &BTreeMap::new(), &CardFacts::none());
        assert_eq!(rows_of(&gone, &id).len(), 4, "the card lists the same rows");
        assert_eq!(rows_of(&gone, &id)[0].host, None, "its facts follow");

        state.items.shift_remove(&item_id("acme-demo-9"));
        let step = gate(&mut state, &BTreeMap::new(), &CardFacts::none(), &later);
        let GateStep::Asked {
            id: again,
            notify: false,
        } = step
        else {
            panic!("{step:?}");
        };
        assert_eq!(again.as_str(), "run-2");
        assert!(
            !state.questions.contains_key(&id),
            "the old card is deleted"
        );
    }

    #[test]
    fn a_state_without_a_batch_asks_no_card() {
        let mut state = state(vec![("acme-demo-7", todo(7))], vec![]);
        let before = state.clone();
        assert_eq!(
            gate(&mut state, &BTreeMap::new(), &CardFacts::none(), &now()),
            GateStep::NoRun
        );
        assert_eq!(state, before);
    }

    /// A start card reads Start and Not now (and the old gate's Yes and No, the same press);
    /// the old gate reads Yes and No only.
    #[test]
    fn a_start_card_reads_start_and_not_now() {
        let card = Question::Start {
            batch: Some(crate::domain::BatchId::new("b2").unwrap()),
            item: None,
            rows: Vec::new(),
            note: None,
            automatic: None,
            since: None,
            asked_at: now(),
        };
        let old: Question = serde_json::from_value(json!({
            "kind": "confirm", "item": null, "repo": "", "question": "Go?", "recommended": null,
            "evidence": "", "options": ["Yes", "No"], "draft": null, "askedAt": now()
        }))
        .unwrap();
        assert_eq!(said(&card, " start "), Some(Said::Start));
        assert_eq!(said(&card, "Not now"), Some(Said::NotNow));
        assert_eq!(said(&card, "yes"), Some(Said::Start));
        assert_eq!(said(&card, "later"), None);
        assert_eq!(said(&old, "Start"), None);
        assert_eq!(said(&old, "No"), Some(Said::NotNow));
        let id = QuestionId::new("b2-3").unwrap();
        assert!(is_gate(&id, &card) && is_gate(&id, &old));
        assert!(!is_gate(&QuestionId::new("acme-demo-7-1").unwrap(), &old));
        assert!(!is_gate(&id, &question(None)), "a choice is no card");
        let loose = Question::Start {
            batch: None,
            item: Some(item_id("acme-demo-7")),
            rows: Vec::new(),
            note: None,
            automatic: None,
            since: None,
            asked_at: now(),
        };
        assert!(!is_gate(
            &QuestionId::new("acme-demo-7-start-1").unwrap(),
            &loose
        ));
    }

    /// An answer to the card `b2-1` over acme/demo#7 changing its row to `rows`.
    fn row_answer(rows: &serde_json::Value) -> InboxDoc {
        serde_json::from_value(json!({
            "kind": "answer", "question": "run-1", "questionAskedAt": now(), "answer": "Start",
            "rows": rows, "attachments": [], "at": now(), "doneAt": null, "note": null
        }))
        .unwrap()
    }

    /// D14: a row's model may change only between its repository's lowest and highest model
    /// (here the defaults, c1/medium to c3/high); a Tier off the ladder is refused too. The
    /// words are the HUD fake's.
    #[test]
    fn a_tier_outside_the_bounds_is_invalid() {
        let mut state = batch();
        gate(&mut state, &BTreeMap::new(), &CardFacts::none(), &now());
        let refusal =
            |rows| super::rows_refusal(&state, &BTreeMap::new(), &clones(), &row_answer(&rows));
        assert_eq!(
            refusal(json!([{"item": "acme-demo-7", "tier": "c4/high", "host": null}])).as_deref(),
            Some("acme-demo-7: c4/high is outside acme/demo's models (c1/medium to c3/high)")
        );
        assert_eq!(
            refusal(json!([{"item": "acme-demo-7", "tier": "c1/low", "host": null}])).as_deref(),
            Some("acme-demo-7: c1/low is outside acme/demo's models (c1/medium to c3/high)")
        );
        assert_eq!(
            refusal(json!([{"item": "acme-demo-7", "tier": "c3/high", "host": "Desktop"}])),
            None
        );
        assert_eq!(refusal(json!([])), None);
    }

    /// D14: a row's machine must hold a clone of its repository; the Tier line comes first.
    #[test]
    fn a_host_without_the_clone_is_invalid() {
        let mut state = batch();
        gate(&mut state, &BTreeMap::new(), &CardFacts::none(), &now());
        let refusal =
            |rows| super::rows_refusal(&state, &BTreeMap::new(), &clones(), &row_answer(&rows));
        assert_eq!(
            refusal(json!([{"item": "acme-demo-7", "tier": "c4/high", "host": "Server"}]))
                .as_deref(),
            Some(
                "acme-demo-7: c4/high is outside acme/demo's models (c1/medium to c3/high)\n\
                 acme-demo-7: Server holds no clone of acme/demo"
            )
        );
        // Not a start card's answer: nothing to check.
        let mut other =
            row_answer(&json!([{"item": "acme-demo-7", "tier": "c4/high", "host": null}]));
        if let InboxDoc::Answer { question, .. } = &mut other {
            *question = QuestionId::new("acme-demo-7-1").unwrap();
        }
        assert_eq!(
            super::rows_refusal(&state, &BTreeMap::new(), &clones(), &other),
            None
        );
    }

    /// A row the answer leaves out, or one the card does not list, refuses nothing: the bounds
    /// changed while the card was open (the ceiling down to c2/high), and the user leaves out
    /// the row whose chip is now outside them.
    #[test]
    fn a_left_out_or_unlisted_row_refuses_nothing() {
        let mut state = batch();
        gate(&mut state, &BTreeMap::new(), &CardFacts::none(), &now());
        let lowered: BTreeMap<InboxId, InboxDoc> = BTreeMap::from([(
            InboxId::new("1793534400000-settings-c").unwrap(),
            serde_json::from_value(json!({"kind": "repoSettings", "repo": "acme/demo",
                "workerCeiling": "c2/high", "at": now(), "doneAt": now(), "note": null}))
            .unwrap(),
        )]);
        let mut answer = row_answer(&json!([
            {"item": "acme-demo-7", "tier": "c3/high", "host": null},
            {"item": "acme-demo-99", "tier": "c4/high", "host": "Nowhere"}
        ]));
        assert_eq!(
            super::rows_refusal(&state, &lowered, &clones(), &answer).as_deref(),
            Some("acme-demo-7: c3/high is outside acme/demo's models (c1/medium to c2/high)"),
            "kept, the row refuses; the unlisted one does not"
        );
        if let InboxDoc::Answer { left_out, .. } = &mut answer {
            *left_out = vec![item_id("acme-demo-7")];
        }
        assert_eq!(
            super::rows_refusal(&state, &lowered, &clones(), &answer),
            None
        );
    }

    /// Spec §5.4: "the usage window is nearly full: the start card says so": within 10 points
    /// of the ask rule's threshold (80 % unless a `settings` doc moves it), or above it.
    #[test]
    fn the_card_says_when_the_week_is_near_the_ask_rule() {
        let mut state = batch();
        let reading = |percent: f64| -> crate::domain::Usage {
            serde_json::from_value(json!({
                "model": "Opus", "modelId": "opus", "effort": null, "fiveHour": null,
                "sevenDay": {"usedPercentage": percent, "resetsAt": now()}, "at": now()
            }))
            .unwrap()
        };
        let mut inbox: BTreeMap<InboxId, InboxDoc> = BTreeMap::new();
        assert_eq!(super::usage_note(&state, &inbox), None, "no reading");
        state.workspace.usage = Some(reading(60.0));
        assert_eq!(super::usage_note(&state, &inbox), None, "far from 80 %");
        state.workspace.usage = Some(reading(72.4));
        assert_eq!(
            super::usage_note(&state, &inbox).as_deref(),
            Some("The week is at 72 %. Starts above 80 % ask first.")
        );
        inbox.insert(
            InboxId::new("1793534400000-settings-u").unwrap(),
            serde_json::from_value(json!({"kind": "settings",
                "usageRules": {"askAbove": 90, "holdAbove": 95},
                "at": now(), "doneAt": now(), "note": null}))
            .unwrap(),
        );
        assert_eq!(
            super::usage_note(&state, &inbox),
            None,
            "the rule moved to 90 %"
        );
    }
}

/// Plan 3B Task 5: a gate per Item (Ruling 3B-P4), later gates (Ruling 3B-P6).
#[cfg(test)]
mod admission_tests {
    use std::collections::{BTreeMap, BTreeSet};

    use serde_json::json;

    use super::{
        Admission, CardFacts, GateStep, LEFT_OUT, LEFT_OUT_ALL, WAITS_FOR_A_GATE, admission,
        admits, gate, held_by_the_gate, is_gate, later_gate, listed, passed,
    };
    use crate::domain::carry::examples::{item, rated, request, state};
    use crate::domain::examples::{at, item_id};
    use crate::domain::item::Pr;
    use crate::domain::workspace::NewItems;
    use crate::domain::{
        HudState, InboxDoc, InboxId, Item, Question, QuestionId, Timestamp, Worker, WorkerState,
    };

    fn now() -> Timestamp {
        at("2026-11-01T12:00:00.000Z")
    }

    fn todo(n: u32) -> Item {
        rated(
            item("acme/demo", n, "todo"),
            "sonnet/high",
            "standard",
            None,
        )
    }

    fn in_review(n: u32, pr: u32) -> Item {
        let mut review = item("acme/demo", n, "in-review");
        review.pr = Some(Pr::opened(pr));
        review
    }

    /// `items` under a Run whose first gate is asked.
    fn asked(items: Vec<(&str, Item)>) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
        let mut state = state(items, vec![]);
        crate::domain::examples::put_batch(&mut state).began_at = 1_761_998_400_000;
        let step = gate(&mut state, &BTreeMap::new(), &CardFacts::none(), &now());
        assert!(matches!(step, GateStep::Asked { .. }), "{step:?}");
        (state, BTreeMap::new())
    }

    /// The open gates of `state`, by id.
    fn gates(state: &HudState) -> Vec<(&QuestionId, &Question)> {
        state
            .questions
            .iter()
            .filter(|(id, question)| is_gate(id, question))
            .collect()
    }

    fn the_gate(state: &HudState) -> (QuestionId, Question) {
        let open = gates(state);
        assert_eq!(open.len(), 1, "{open:?}");
        (open[0].0.clone(), open[0].1.clone())
    }

    fn items_of(question: &Question) -> Vec<String> {
        listed(question)
            .unwrap()
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect()
    }

    /// The PR each row of `question` follows, by its Item.
    fn follows_of(question: &Question) -> Vec<(&str, Option<u32>)> {
        match question {
            Question::Start { rows, .. } => rows
                .iter()
                .map(|row| (row.item.as_str(), row.follows))
                .collect(),
            other => panic!("{other:?}"),
        }
    }

    /// The live batch's rule for new Items set to `rule`.
    fn new_items(state: &mut HudState, rule: NewItems) {
        state.workspace.live_mut().unwrap().new_items = rule;
    }

    /// A taken answer `text` to the gate `question`, with `left_out` and `note`.
    fn answered(
        inbox: &mut BTreeMap<InboxId, InboxDoc>,
        (gate, asked): &(QuestionId, Question),
        text: &str,
        left_out: &[&str],
        note: Option<&str>,
    ) {
        let doc: InboxDoc = serde_json::from_value(json!({
            "kind": "answer", "question": gate, "questionAskedAt": asked.asked_at(),
            "answer": text, "leftOut": left_out, "attachments": [],
            "at": now(), "doneAt": now(), "note": note
        }))
        .unwrap();
        let k = inbox.len() + 1;
        inbox.insert(
            InboxId::new(format!("17935344000{k:02}-answer-g{k}")).unwrap(),
            doc,
        );
    }

    /// `items` under a Run whose first gate was answered Yes, leaving `left_out` out.
    fn past_yes(
        items: Vec<(&str, Item)>,
        left_out: &[&str],
    ) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
        let (state, mut inbox) = asked(items);
        answered(&mut inbox, &the_gate(&state), "Yes", left_out, None);
        assert!(passed(&state, &inbox));
        (state, inbox)
    }

    fn later(state: &mut HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> GateStep {
        later_gate(state, inbox, &BTreeSet::new(), &CardFacts::none(), &now())
    }

    /// A rated `todo` Item that came after the first Yes.
    fn came(state: &mut HudState, n: u32) {
        state
            .items
            .insert(item_id(&format!("acme-demo-{n}")), todo(n));
    }

    /// The first gate lists every `todo` Item (rated or not) and every followed PR's Item.
    #[test]
    fn the_first_gate_lists_its_items_and_every_in_review_pr() {
        let inbox = BTreeMap::new();
        let mut state = state(
            vec![
                ("acme-demo-7", todo(7)),
                ("acme-demo-21", in_review(21, 31)),
                ("acme-demo-5", item("acme/demo", 5, "blocked")),
                ("acme-demo-9", item("acme/demo", 9, "todo")),
            ],
            vec![],
        );
        crate::domain::examples::put_batch(&mut state);
        gate(&mut state, &inbox, &CardFacts::none(), &now());
        let (_, asked) = the_gate(&state);
        assert_eq!(
            items_of(&asked),
            ["acme-demo-7", "acme-demo-9", "acme-demo-21"]
        );
        assert_eq!(
            follows_of(&asked),
            [
                ("acme-demo-7", None),
                ("acme-demo-9", None),
                ("acme-demo-21", Some(31))
            ]
        );
    }

    #[test]
    fn a_yes_admits_its_rows_but_the_left_out_ones() {
        let (state, inbox) = past_yes(
            vec![
                ("acme-demo-7", todo(7)),
                ("acme-demo-8", todo(8)),
                ("acme-demo-21", in_review(21, 31)),
            ],
            &["acme-demo-8"],
        );
        assert_eq!(
            admission(&state, &inbox, &item_id("acme-demo-7")),
            Admission::Admitted
        );
        assert_eq!(
            admission(&state, &inbox, &item_id("acme-demo-21")),
            Admission::Admitted
        );
        assert_eq!(
            admission(&state, &inbox, &item_id("acme-demo-8")),
            Admission::LeftOut
        );
        assert_eq!(
            held_by_the_gate(&state, &inbox, &item_id("acme-demo-8")),
            Some(LEFT_OUT)
        );
        assert_eq!(
            held_by_the_gate(&state, &inbox, &item_id("acme-demo-7")),
            None
        );
    }

    /// Review Focus 3: a left-out row stays out for the Run, whatever its issue does: no
    /// later gate lists it again.
    #[test]
    fn a_left_out_row_stays_out_after_its_issue_changes() {
        let (mut state, inbox) = past_yes(
            vec![("acme-demo-7", todo(7)), ("acme-demo-8", todo(8))],
            &["acme-demo-8"],
        );
        let changed = state.items.get_mut(&item_id("acme-demo-8")).unwrap();
        changed.title = "Issue 8, rewritten".to_owned();
        *changed = rated(changed.clone(), "opus/medium", "standard", Some("h2"));

        assert_eq!(
            admission(&state, &inbox, &item_id("acme-demo-8")),
            Admission::LeftOut
        );
        assert_eq!(later(&mut state, &inbox), GateStep::NoRows);
        assert_eq!(gates(&state).len(), 1, "the first gate alone");
    }

    /// A 3A store's gate has no `items`: its Yes admits every Item, today's rule.
    #[test]
    fn a_gate_from_3a_without_items_admits_every_item() {
        let (mut state, mut inbox) = asked(vec![("acme-demo-7", todo(7))]);
        let (gate_id, _) = the_gate(&state);
        let asked: Question = serde_json::from_value(json!({
            "kind": "confirm", "item": null, "repo": "", "question": "Start?",
            "recommended": null, "evidence": "", "options": ["Yes", "No"], "draft": null,
            "askedAt": now()
        }))
        .unwrap();
        state.questions.insert(gate_id.clone(), asked.clone());
        answered(&mut inbox, &(gate_id, asked), "Yes", &[], None);
        came(&mut state, 9);

        assert!(admits(&state, &inbox, &item_id("acme-demo-7")));
        assert!(admits(&state, &inbox, &item_id("acme-demo-9")));
        assert_eq!(later(&mut state, &inbox), GateStep::NoRows);
    }

    /// The batch's `newItems: start` (spec §5.4): a new Item starts with no card.
    #[test]
    fn under_new_items_start_a_new_item_starts_without_a_card() {
        let (mut state, inbox) = past_yes(vec![("acme-demo-7", todo(7))], &[]);
        new_items(&mut state, NewItems::Start);
        came(&mut state, 9);

        assert!(admits(&state, &inbox, &item_id("acme-demo-9")));
        assert_eq!(
            held_by_the_gate(&state, &inbox, &item_id("acme-demo-9")),
            None
        );
        assert_eq!(later(&mut state, &inbox), GateStep::NoRows);
    }

    /// The batch's `newItems: ask` (the default): a new Item waits for a later start card.
    #[test]
    fn under_new_items_ask_a_new_item_waits_for_a_later_card() {
        let (mut state, inbox) = past_yes(vec![("acme-demo-7", todo(7))], &[]);
        came(&mut state, 9);

        assert_eq!(
            held_by_the_gate(&state, &inbox, &item_id("acme-demo-9")),
            Some(WAITS_FOR_A_GATE)
        );
        let step = later(&mut state, &inbox);
        let GateStep::Asked {
            id: gate_id,
            notify: true,
        } = step
        else {
            panic!("{step:?}");
        };
        assert_eq!(gate_id.as_str(), "run-2");
        let Question::Start {
            batch, item, rows, ..
        } = &state.questions[&gate_id]
        else {
            panic!()
        };
        assert_eq!(
            (batch.as_ref().map(crate::domain::BatchId::as_str), item),
            (Some("run"), &None)
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(state.questions[&gate_id].text(), "Start this Item?");
    }

    /// The later gate lists the rows no answered gate lists: not the first gate's Items,
    /// not a parked one, not one with a live Worker, not an unrated one; the plan in the
    /// first gate's formats.
    #[test]
    fn the_later_gate_lists_only_the_new_rows() {
        let (mut state, inbox) = past_yes(
            vec![
                ("acme-demo-7", todo(7)),
                ("acme-demo-21", in_review(21, 31)),
            ],
            &[],
        );
        came(&mut state, 9);
        came(&mut state, 10);
        state
            .items
            .insert(item_id("acme-demo-11"), item("acme/demo", 11, "todo"));
        let mut live = todo(12);
        live.worker = Some(Worker::new(WorkerState::Working, None));
        state.items.insert(item_id("acme-demo-12"), live);
        state
            .items
            .insert(item_id("acme-demo-22"), in_review(22, 32));
        let parked = BTreeSet::from([item_id("acme-demo-10")]);

        let step = later_gate(&mut state, &inbox, &parked, &CardFacts::none(), &now());
        let GateStep::Asked { id: gate_id, .. } = step else {
            panic!("{step:?}");
        };
        let asked = &state.questions[&gate_id];
        assert_eq!(items_of(asked), ["acme-demo-9", "acme-demo-22"]);
        assert_eq!(
            follows_of(asked),
            [("acme-demo-9", None), ("acme-demo-22", Some(32))]
        );
    }

    #[test]
    fn an_item_rated_while_a_later_gate_is_open_replaces_it_without_notify() {
        let (mut state, inbox) = past_yes(vec![("acme-demo-7", todo(7))], &[]);
        came(&mut state, 9);
        let GateStep::Asked {
            id: first,
            notify: true,
        } = later(&mut state, &inbox)
        else {
            panic!()
        };
        assert_eq!(later(&mut state, &inbox), GateStep::Kept);

        came(&mut state, 10);
        let step = later(&mut state, &inbox);
        let GateStep::Asked {
            id: second,
            notify: false,
        } = step
        else {
            panic!("{step:?}");
        };
        assert_ne!(first, second);
        assert!(
            !state.questions.contains_key(&first),
            "the old one is deleted"
        );
        assert_eq!(
            items_of(&state.questions[&second]),
            ["acme-demo-9", "acme-demo-10"]
        );
    }

    /// 3B-U5: a later gate's No leaves its rows out and the Run goes on; the next rows ask
    /// a new gate without them.
    #[test]
    fn a_later_gates_no_leaves_its_rows_out_and_the_run_goes_on() {
        let (mut state, mut inbox) = past_yes(vec![("acme-demo-7", todo(7))], &[]);
        came(&mut state, 9);
        later(&mut state, &inbox);
        let later_gate_asked = gates(&state)
            .into_iter()
            .find(|(gate_id, _)| gate_id.as_str() == "run-2")
            .map(|(gate_id, q)| (gate_id.clone(), q.clone()))
            .unwrap();
        answered(&mut inbox, &later_gate_asked, "No", &[], Some(LEFT_OUT_ALL));

        assert_eq!(
            admission(&state, &inbox, &item_id("acme-demo-9")),
            Admission::LeftOut
        );
        assert!(passed(&state, &inbox), "the batch goes on");
        came(&mut state, 10);
        let GateStep::Asked { id: third, .. } = later(&mut state, &inbox) else {
            panic!()
        };
        assert_eq!(items_of(&state.questions[&third]), ["acme-demo-10"]);
    }

    #[test]
    fn a_later_gate_with_no_row_left_is_deleted() {
        let (mut state, inbox) = past_yes(vec![("acme-demo-7", todo(7))], &[]);
        came(&mut state, 9);
        later(&mut state, &inbox);
        assert_eq!(gates(&state).len(), 2);

        state.items.get_mut(&item_id("acme-demo-9")).unwrap().class = crate::domain::Class::Done;
        assert_eq!(later(&mut state, &inbox), GateStep::NoRows);
        assert_eq!(
            gates(&state)
                .iter()
                .map(|(gate_id, _)| gate_id.as_str())
                .collect::<Vec<_>>(),
            ["run-1"]
        );
    }

    #[test]
    fn an_answered_later_gate_goes_once_its_items_ended() {
        let (mut state, mut inbox) = past_yes(vec![("acme-demo-7", todo(7))], &[]);
        came(&mut state, 9);
        came(&mut state, 10);
        later(&mut state, &inbox);
        let second = gates(&state)
            .into_iter()
            .find(|(gate_id, _)| gate_id.as_str() == "run-2")
            .map(|(gate_id, q)| (gate_id.clone(), q.clone()))
            .unwrap();
        answered(&mut inbox, &second, "Yes", &["acme-demo-10"], None);
        state.items.get_mut(&item_id("acme-demo-9")).unwrap().class = crate::domain::Class::Done;

        assert_eq!(later(&mut state, &inbox), GateStep::NoRows);
        assert_eq!(
            gates(&state).len(),
            2,
            "run-2 still decides the left-out #10"
        );
        // Its PR merged by hand (or its issue closed): still out, so the gate stays while the
        // Item exists (the fix round of Task 5: `admission` must keep reading it).
        state.items.get_mut(&item_id("acme-demo-10")).unwrap().class = crate::domain::Class::Done;
        assert_eq!(later(&mut state, &inbox), GateStep::NoRows);
        assert_eq!(gates(&state).len(), 2, "a left-out done Item is still out");
        assert_eq!(
            admission(&state, &inbox, &item_id("acme-demo-10")),
            Admission::LeftOut
        );
        state.items.shift_remove(&item_id("acme-demo-10"));
        assert_eq!(later(&mut state, &inbox), GateStep::NoRows);
        assert_eq!(gates(&state).len(), 1, "run-2 is gone");
        assert!(passed(&state, &inbox), "the first gate stays");
    }

    /// Review Focus 1: the batch's rule turned `start` while its row waits on an open later
    /// card: the Item is admitted now, and the card is asked again without it (here: deleted).
    #[test]
    fn new_items_start_with_its_row_on_an_open_card_admits_it_and_asks_again() {
        let (mut state, inbox) = past_yes(vec![("acme-demo-7", todo(7))], &[]);
        came(&mut state, 9);
        later(&mut state, &inbox);
        assert_eq!(gates(&state).len(), 2);

        new_items(&mut state, NewItems::Start);

        assert!(admits(&state, &inbox, &item_id("acme-demo-9")));
        assert_eq!(later(&mut state, &inbox), GateStep::NoRows);
        assert_eq!(gates(&state).len(), 1);
    }

    /// Ruling R1 (P4): a PR found after the first Yes goes to a start card (spec §7), whatever
    /// the batch's rule for new Items; only the old automatic PR gate went.
    #[test]
    fn under_new_items_start_a_pr_found_after_the_first_yes_still_waits_for_a_later_card() {
        let (mut state, inbox) = past_yes(vec![("acme-demo-7", todo(7))], &[]);
        new_items(&mut state, NewItems::Start);
        state
            .items
            .insert(item_id("acme-demo-22"), in_review(22, 32));

        assert_eq!(
            held_by_the_gate(&state, &inbox, &item_id("acme-demo-22")),
            Some(WAITS_FOR_A_GATE)
        );
        let GateStep::Asked { id: gate_id, .. } = later(&mut state, &inbox) else {
            panic!()
        };
        assert_eq!(items_of(&state.questions[&gate_id]), ["acme-demo-22"]);
    }

    #[test]
    fn under_new_items_start_a_pr_takes_no_step_before_the_first_yes() {
        let (mut state, inbox) = asked(vec![("acme-demo-22", in_review(22, 32))]);
        new_items(&mut state, NewItems::Start);

        assert!(!admits(&state, &inbox, &item_id("acme-demo-22")));
        assert_eq!(
            held_by_the_gate(&state, &inbox, &item_id("acme-demo-22")),
            None
        );
    }

    #[test]
    fn a_pr_found_after_the_first_yes_waits_for_a_later_card() {
        let (mut state, inbox) = past_yes(vec![("acme-demo-7", todo(7))], &[]);
        state
            .items
            .insert(item_id("acme-demo-22"), in_review(22, 32));

        assert_eq!(
            held_by_the_gate(&state, &inbox, &item_id("acme-demo-22")),
            Some(WAITS_FOR_A_GATE)
        );
        let GateStep::Asked { id: gate_id, .. } = later(&mut state, &inbox) else {
            panic!()
        };
        assert_eq!(items_of(&state.questions[&gate_id]), ["acme-demo-22"]);
        assert_eq!(
            follows_of(&state.questions[&gate_id]),
            [("acme-demo-22", Some(32))]
        );
    }

    /// I1: an Item started under `newItems: auto` whose Worker's `PR:` line opened its PR is
    /// the app's own: no later card for its PR.
    #[test]
    fn the_apps_own_pr_needs_no_later_card() {
        let (mut state, inbox) = past_yes(vec![("acme-demo-7", todo(7))], &[]);
        let mut own = in_review(22, 32);
        own.add_line(
            &now(),
            "PR #32 opened: https://github.com/acme/demo/pull/32".to_owned(),
        );
        state.items.insert(item_id("acme-demo-22"), own);

        assert!(admits(&state, &inbox, &item_id("acme-demo-22")));
        assert_eq!(later(&mut state, &inbox), GateStep::NoRows);
    }

    /// Final review I1: a new Run's board step adopts a live Worker, whose `PR:` line lands
    /// past `beganAt`: its read must take no step while the first gate is open.
    #[test]
    fn an_adopted_workers_pr_waits_for_the_first_yes() {
        let mut own = in_review(22, 32);
        own.add_line(
            &now(),
            "PR #32 opened: https://github.com/acme/demo/pull/32".to_owned(),
        );
        let (state, _) = asked(vec![("acme-demo-22", own)]);

        assert_eq!(
            admission(&state, &BTreeMap::new(), &item_id("acme-demo-22")),
            Admission::WaitsForAGate
        );
    }

    /// Final review I5: a cherry-pick Item (its merge was admitted) needs no later gate, even
    /// before its PR opened: a start the guard held, or a block, starts on a `retry`. Before the
    /// first Yes (a new Run's carry keeps one) it waits as every Item does.
    #[test]
    fn a_cherry_pick_needs_no_later_gate() {
        let mut picking = in_review(22, 32);
        picking.class = crate::domain::Class::CherryPick;
        picking.pr = None;
        picking.cherry_pick_of = Some(31);

        let (state, _) = asked(vec![("acme-demo-22", picking.clone())]);
        assert!(!admits(&state, &BTreeMap::new(), &item_id("acme-demo-22")));

        let (mut state, inbox) = past_yes(vec![("acme-demo-7", todo(7))], &[]);
        state.items.insert(item_id("acme-demo-22"), picking);
        assert!(admits(&state, &inbox, &item_id("acme-demo-22")));
        assert_eq!(
            held_by_the_gate(&state, &inbox, &item_id("acme-demo-22")),
            None
        );
    }

    #[test]
    fn a_request_after_the_first_yes_needs_no_gate() {
        let (mut state, inbox) = past_yes(vec![("acme-demo-7", todo(7))], &[]);
        state.items.insert(
            item_id("acme-demo-req-1"),
            rated(
                request("acme/demo", 1, "Add a duration column"),
                "sonnet/medium",
                "standard",
                None,
            ),
        );

        assert!(admits(&state, &inbox, &item_id("acme-demo-req-1")));
        assert_eq!(later(&mut state, &inbox), GateStep::NoRows);
    }

    #[test]
    fn answered_gates_stay_when_a_new_gate_is_asked() {
        let (mut state, inbox) = past_yes(vec![("acme-demo-7", todo(7))], &[]);
        came(&mut state, 9);

        later(&mut state, &inbox);

        assert_eq!(
            gates(&state)
                .iter()
                .map(|(gate_id, _)| gate_id.as_str())
                .collect::<Vec<_>>(),
            ["run-1", "run-2"]
        );
    }

    /// Ruling 3B-P11: a Run-blocked Item's PR is read, never gated.
    #[test]
    fn no_gate_lists_a_run_blocked_items_pr() {
        let mut blocked = item("acme/demo", 5, "blocked");
        blocked.pr = Some(Pr::opened(35));
        blocked.next = Some(crate::domain::follow::PR_CLOSED.to_owned());
        let (mut state, inbox) = past_yes(
            vec![("acme-demo-7", todo(7)), ("acme-demo-5", blocked)],
            &[],
        );
        let (_, first) = the_gate(&state);
        assert!(
            crate::domain::probe::followed_prs(&state).contains_key(&item_id("acme-demo-5")),
            "the batch reads it"
        );
        assert_eq!(items_of(&first), ["acme-demo-7"]);

        assert_eq!(later(&mut state, &inbox), GateStep::NoRows);
        assert!(
            admits(&state, &inbox, &item_id("acme-demo-5")),
            "its reads act"
        );
    }
}
