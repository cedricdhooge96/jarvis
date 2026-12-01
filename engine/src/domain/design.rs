//! The design route rules (spec §7, Plan 2C): the design Agent's prompt, the `PROPOSALS:`
//! block its turn ends on, the route `choice` and the pick `choice`, and the `{design}` value
//! a Worker's prompt gets from their answers. The pick takes a proposal, a design's URL or a
//! `Revise: <feedback>` answer (issue #3): a revise ends the pick's round and starts the design
//! Agent again ([`wants_proposals`]), its `{answers}` naming each earlier round's proposals and
//! feedback ([`rounds`], [`with_rounds`]), and its proposals ask the pick of the next round. The
//! Agent's start and the Questions' asking are `rules`' and `answers`'; this module only
//! decides.

use std::collections::BTreeMap;
use std::path::Path;

use super::HudState;
use super::flow::StepSettings;
use super::ids::{InboxId, ItemId, Timestamp};
use super::inbox::InboxDoc;
use super::item::{Item, ItemNumber};
use super::prompt::{self, Frame, PromptStep};
use super::question::Question;
use super::repo_asks::taken_answer;
use super::template::TemplateError;

// The design Agent's prompt is the frame `engine/prompts/design.frame.md` around step 4b's
// editable text (`engine/prompts/design.md`, D15). The frame's names are `n`, `repo`, `clone`,
// `facts`, `issue`, `system`, `answers` and `copies` (3A-U6: the folder it saves each
// proposal's page in, `design_check::copies_folder` on the clone's host).

/// `{answers}` with no answer (`worker::answers_text`'s word for none).
const NO_ANSWERS: &str = "none";

/// The line a design Agent's proposals follow.
const PROPOSALS: &str = "PROPOSALS:";

/// The most proposals a design Agent may give.
const MAX_PROPOSALS: usize = 5;

/// Whether the route `choice` offers [`GENERATE`]: claim 6 (a background Agent can publish an
/// artifact). Task 8 sets it from "Task 1's results"; false drops the option (2C-U4).
const GENERATE_OFFERED: bool = true;

/// The route option that runs the design Agent.
pub(crate) const GENERATE: &str = "Generate 3 to 5 proposals";

/// The route option that answers with an existing design's URL, as free text.
pub(crate) const EXISTING: &str = "Use an existing design (answer with its URL)";

/// The route option that leaves the design to the Worker: no design is given, and it follows
/// the screens the code already has (final review 3: no Worker has its own design rules).
pub(crate) const OWN_DESIGN: &str = "Let the Worker design it from the issue";

/// What [`OWN_DESIGN`] read before the final review: an old store's answer still routes.
const OLD_OWN_DESIGN: &str = "Follow the worker skill's design rule";

/// `{design}` when the route is [`OWN_DESIGN`] (Ruling 2C-P8, final review 3).
pub(crate) const OWN_DESIGN_VALUE: &str =
    "none given: design it from the issue and the screens the code already has";

/// The note of a route answer that is neither an option nor an `http(s)` URL.
pub(crate) const NOT_A_URL: &str = "answer with the design's URL";

/// The note of a pick answer that names no proposal, no `http(s)` URL and no revise with its
/// feedback.
pub(crate) const NOT_A_PICK: &str =
    "answer with a proposal, the design's URL or Revise: <your feedback>";

/// What a pick answer that asks for new proposals starts with (any case), its feedback after
/// it (issue #3).
const REVISE: &str = "revise:";

/// The pick option that asks for a new round: the user answers `Revise: <feedback>` as free
/// text; the option itself, picked as is, has no feedback and is [`NOT_A_PICK`], as the route's
/// [`EXISTING`] is [`NOT_A_URL`].
pub(crate) const REVISE_OPTION: &str = "New proposals (answer Revise: <your feedback>)";

/// The `next` of a rated `design: needed` Item whose route is Generate, before the gate's Yes.
pub(crate) const DESIGN_WAITS_FOR_GATE: &str = "design: waits for the gate";

/// The route `choice`'s `evidence`, which tells it from every other Question.
const ROUTE_EVIDENCE: &str = "the rating says the issue needs a design";

/// The pick `choice`'s `evidence`, which tells it from every other Question.
const PICK_EVIDENCE: &str = "the design Agent's proposals";

/// Why a `PROPOSALS:` block is refused.
const NO_PROPOSAL_LINE: &str = "no proposal line";
const MORE_THAN_FIVE: &str = "more than 5 proposals";
const LINE_WITHOUT_URL: &str = "a line without a URL";
const LINE_WITHOUT_TITLE: &str = "a line without a title";

/// What the design Agent's prompt is filled from.
#[derive(Debug, Clone)]
pub(crate) struct DesignInput<'a> {
    /// The Item's number.
    pub n: &'a ItemNumber,
    /// `owner/name`.
    pub repo: &'a str,
    /// The clone the Agent's worktree is under.
    pub clone: &'a Path,
    /// `{facts}`: the issue as the rating read it (its title, TLDR and links).
    pub facts: String,
    /// `{issue}`: the issue's text the start read, fenced as data (`worker::issue_text`): the
    /// Agent has no `gh` (P1 review Minor 1).
    pub issue: String,
    /// The Setup's design system.
    pub system: &'a str,
    /// `{answers}`: the owner's answers to the rating's Questions, as the Worker gets them
    /// (`worker::answers_text`; `none` when there are none).
    pub answers: String,
    /// `{copies}`: the folder on the clone's host the Agent saves each proposal's page in, as
    /// `<k>.html` (3A-U6), so the design check reads a local copy.
    pub copies: &'a Path,
    /// Step 4b's settings: its full prompt and "Your instructions" (D15).
    pub step: &'a StepSettings,
}

/// One design proposal: its title and the artifact's URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Proposal {
    /// A short title.
    pub title: String,
    /// The published artifact's `http(s)` URL.
    pub url: String,
}

impl Proposal {
    /// The pick `choice`'s option for it: `<title> <url>`.
    #[must_use]
    fn option(&self) -> String {
        format!("{} {}", self.title, self.url)
    }
}

/// What an answer to the pick `choice` says ([`pick_of`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickAnswer<'a> {
    /// The design at this `http(s)` URL: an option `<title> <url>`, or a URL as free text.
    Design(&'a str),
    /// New proposals, drawn from this feedback (`Revise: <feedback>`, issue #3).
    Revise(&'a str),
}

/// One ended round of the pick (issue #3): the proposals its pick offered and the feedback its
/// `Revise:` answer gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Round {
    /// The proposals the round's pick offered, in its order.
    pub proposals: Vec<Proposal>,
    /// The owner's feedback on them.
    pub feedback: String,
}

/// How an Item gets its design: the route `choice`'s answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Route {
    /// The design Agent draws proposals, and the pick chooses one.
    Generate,
    /// An existing design, at this URL.
    Existing(String),
    /// No design given: the Worker designs it from the issue ([`OWN_DESIGN`]).
    OwnDesign,
}

/// The design Agent's prompt (`prompt::compose`) filled from `input`, in one pass: the
/// issue's text in `{facts}` is never filled again.
///
/// # Errors
///
/// [`TemplateError::Missing`] when the template holds a name the input has no value for.
pub(crate) fn prompt(input: DesignInput<'_>) -> Result<String, TemplateError> {
    let frame = Frame::of(PromptStep::Design)
        .with("n", input.n.to_string())
        .with("repo", input.repo)
        .with("clone", input.clone.display().to_string())
        .with("facts", input.facts)
        .with("issue", input.issue)
        .with("system", input.system)
        .with("answers", input.answers)
        .with("copies", input.copies.display().to_string());
    prompt::compose(PromptStep::Design, input.step, &frame)
}

/// The proposals of a design Agent's ended turn: the non-empty lines after its last
/// [`PROPOSALS`] line, each `<title> <url>` with an `http(s)` URL as its last word, 1 to 5.
/// None: no `PROPOSALS:` line (the no-result path). `Err` names why the block is refused.
#[must_use]
pub(crate) fn parse(last_text: &str) -> Option<Result<Vec<Proposal>, String>> {
    let lines: Vec<&str> = last_text.lines().map(str::trim).collect();
    let start = lines.iter().rposition(|line| *line == PROPOSALS)?;
    Some(proposals(&lines[start + 1..]))
}

/// The proposals of the lines after a `PROPOSALS:` line, blank lines skipped.
fn proposals(lines: &[&str]) -> Result<Vec<Proposal>, String> {
    let lines: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return Err(NO_PROPOSAL_LINE.to_owned());
    }
    if lines.len() > MAX_PROPOSALS {
        return Err(MORE_THAN_FIVE.to_owned());
    }
    lines
        .into_iter()
        .map(|line| proposal_of(line).map_err(str::to_owned))
        .collect()
}

/// The proposal of one line `<title> <url>`, its URL the last word.
fn proposal_of(line: &str) -> Result<Proposal, &'static str> {
    let (title, url) = line.rsplit_once(char::is_whitespace).unwrap_or(("", line));
    if !is_http_url(url) {
        return Err(LINE_WITHOUT_URL);
    }
    let title = title.trim();
    if title.is_empty() {
        return Err(LINE_WITHOUT_TITLE);
    }
    Ok(Proposal {
        title: title.to_owned(),
        url: url.to_owned(),
    })
}

/// Whether `text` is one `http://` or `https://` URL with something after the scheme.
fn is_http_url(text: &str) -> bool {
    !text.contains(char::is_whitespace)
        && ["http://", "https://"].iter().any(|scheme| {
            text.strip_prefix(scheme)
                .is_some_and(|rest| !rest.is_empty())
        })
}

/// The route `choice` "<title>: how do we get a design?" of `item` (`item_id`), asked at
/// `now`: [`GENERATE`] while [`GENERATE_OFFERED`], then [`EXISTING`] and [`OWN_DESIGN`].
#[must_use]
pub(crate) fn route_choice(item: &Item, item_id: &ItemId, now: &Timestamp) -> Question {
    route_choice_offering(item, item_id, GENERATE_OFFERED, now)
}

/// [`route_choice`], with [`GENERATE`] offered or not.
fn route_choice_offering(
    item: &Item,
    item_id: &ItemId,
    generate: bool,
    now: &Timestamp,
) -> Question {
    let options = [GENERATE, EXISTING, OWN_DESIGN]
        .into_iter()
        .filter(|option| generate || *option != GENERATE)
        .map(str::to_owned)
        .collect();
    Question::Choice {
        item: Some(item_id.clone()),
        repo: None,
        question: format!("{}: how do we get a design?", item.title),
        recommended: None,
        why: None,
        evidence: ROUTE_EVIDENCE.to_owned(),
        options,
        notes: None,
        draft: None,
        merge: None,
        clean_up: None,
        setup: None,
        round: None,
        dispute: None,
        asked_at: now.clone(),
    }
}

/// The pick `choice` "<title>: which design?" of `item` (`item_id`) in its `round` (from 1,
/// [`next_round`]), one `<title> <url>` option per proposal, then [`REVISE_OPTION`], asked at
/// `now`.
#[must_use]
pub(crate) fn pick_choice(
    item: &Item,
    item_id: &ItemId,
    proposals: &[Proposal],
    round: u32,
    now: &Timestamp,
) -> Question {
    Question::Choice {
        item: Some(item_id.clone()),
        repo: None,
        question: format!("{}: which design?", item.title),
        recommended: None,
        why: None,
        evidence: PICK_EVIDENCE.to_owned(),
        options: proposals
            .iter()
            .map(Proposal::option)
            .chain([REVISE_OPTION.to_owned()])
            .collect(),
        notes: None,
        draft: None,
        merge: None,
        clean_up: None,
        setup: None,
        round: Some(round),
        dispute: None,
        asked_at: now.clone(),
    }
}

/// Whether `question` is a route `choice` ([`route_choice`]).
#[must_use]
pub(crate) fn is_route(question: &Question) -> bool {
    matches!(question, Question::Choice { evidence, .. } if evidence == ROUTE_EVIDENCE)
}

/// Whether `question` is a pick `choice` ([`pick_choice`]).
#[must_use]
pub(crate) fn is_pick(question: &Question) -> bool {
    matches!(question, Question::Choice { evidence, .. } if evidence == PICK_EVIDENCE)
}

/// The route an answer to the route `choice` names: [`GENERATE`] or [`OWN_DESIGN`] (or an old
/// store's [`OLD_OWN_DESIGN`]; trimmed, in any case), or free text whose last word is an `http(s)` URL, as `picked_url` reads
/// a pick. [`EXISTING`] itself, or any other text, is `Err(NOT_A_URL)`.
///
/// # Errors
///
/// [`NOT_A_URL`] when the answer names no route.
pub(crate) fn route_of(answer: &str) -> Result<Route, &'static str> {
    let answer = answer.trim();
    if answer.eq_ignore_ascii_case(GENERATE) {
        Ok(Route::Generate)
    } else if answer.eq_ignore_ascii_case(OWN_DESIGN) || answer.eq_ignore_ascii_case(OLD_OWN_DESIGN)
    {
        Ok(Route::OwnDesign)
    } else {
        picked_url(answer)
            .map(|url| Route::Existing(url.to_owned()))
            .ok_or(NOT_A_URL)
    }
}

/// What `answer` to the pick `choice` says: `Revise: <feedback>` (trimmed, `Revise:` in any
/// case, some feedback after it) asks for new proposals, whatever URL the feedback holds;
/// else an option `<title> <url>`, or an `http(s)` URL as free text, names a design.
///
/// # Errors
///
/// [`NOT_A_PICK`] for any other answer: a revise with no feedback, [`REVISE_OPTION`] itself.
pub(crate) fn pick_of(answer: &str) -> Result<PickAnswer<'_>, &'static str> {
    let answer = answer.trim();
    let feedback = answer
        .get(..REVISE.len())
        .filter(|lead| lead.eq_ignore_ascii_case(REVISE))
        .and_then(|_| answer.get(REVISE.len()..))
        .map(str::trim);
    match feedback {
        Some("") => Err(NOT_A_PICK),
        Some(feedback) => Ok(PickAnswer::Revise(feedback)),
        None => picked_url(answer).map(PickAnswer::Design).ok_or(NOT_A_PICK),
    }
}

/// The URL a pick answer names: its last word, when that is an `http(s)` URL (an option
/// `<title> <url>`, or a URL as free text).
fn picked_url(answer: &str) -> Option<&str> {
    answer
        .split_whitespace()
        .last()
        .filter(|word| is_http_url(word))
}

/// The `{design}` of `item` from the taken answers in `inbox` (with no note): the route's
/// Existing URL; [`OWN_DESIGN_VALUE`] for the Worker's own design; for Generate, the URL the taken
/// pick names. None while the route or the pick has no such answer.
#[must_use]
pub(crate) fn design_value(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> Option<String> {
    match route(state, inbox, item)? {
        Route::Existing(url) => Some(url),
        Route::OwnDesign => Some(OWN_DESIGN_VALUE.to_owned()),
        Route::Generate => match pick_of(newest_answer(state, inbox, item, is_pick)?) {
            Ok(PickAnswer::Design(url)) => Some(url.to_owned()),
            Ok(PickAnswer::Revise(_)) | Err(_) => None,
        },
    }
}

/// The route of `item` its newest route `choice` with a taken answer (no note) names; none
/// while no route answer is taken, or the one taken names no route.
#[must_use]
pub(crate) fn route(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> Option<Route> {
    route_of(newest_answer(state, inbox, item, is_route)?).ok()
}

/// Whether `item`'s design Agent is to draw proposals (issue #3): it has no pick `choice` yet,
/// or its newest taken pick answer is a `Revise:` one, which ended that round. An open pick
/// holds the Item's start as any open `choice` does (`dispatch::waits_on_rating`).
#[must_use]
pub(crate) fn wants_proposals(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> bool {
    !has_pick(state, item)
        || matches!(
            newest_answer(state, inbox, item, is_pick).map(pick_of),
            Some(Ok(PickAnswer::Revise(_)))
        )
}

/// The ended rounds of `item`'s pick, oldest first (issue #3): each pick `choice` whose taken
/// answer (no note) is a `Revise:` one, with the proposals it offered (its options but
/// [`REVISE_OPTION`]) and that feedback. A pick asked again for a refused answer is no round of
/// its own: the refused answer carries its note.
#[must_use]
pub(crate) fn rounds(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> Vec<Round> {
    let mut ended: Vec<_> = state
        .questions
        .iter()
        .filter(|(_, question)| is_pick(question) && question.item() == Some(item))
        .filter_map(|(id, question)| {
            let Ok(PickAnswer::Revise(feedback)) = pick_of(taken_answer(id, question, inbox)?)
            else {
                return None;
            };
            let proposals = question
                .options()
                .iter()
                .filter_map(|option| proposal_of(option).ok())
                .collect();
            let round = Round {
                proposals,
                feedback: feedback.to_owned(),
            };
            Some((question.asked_at().epoch_millis(), round))
        })
        .collect();
    ended.sort_by_key(|(asked_at, _)| *asked_at);
    ended.into_iter().map(|(_, round)| round).collect()
}

/// The round of `item`'s next pick: one past its ended [`rounds`].
#[must_use]
pub(crate) fn next_round(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> u32 {
    u32::try_from(rounds(state, inbox, item).len())
        .unwrap_or(u32::MAX - 1)
        .saturating_add(1)
}

/// The design Agent's `{answers}` (issue #3): the owner's `answers` text (`none` when there
/// are none), then each ended round's proposals and the owner's feedback on them; `answers`
/// alone with no round.
#[must_use]
pub(crate) fn with_rounds(answers: String, rounds: &[Round]) -> String {
    if rounds.is_empty() {
        return answers;
    }
    let owners = (answers != NO_ANSWERS).then_some(answers);
    let ended = rounds.iter().zip(1..).map(|(round, k)| {
        let proposals: Vec<String> = round.proposals.iter().map(Proposal::option).collect();
        format!(
            "Round {k}'s proposals, which the owner did not pick:\n{}\nThe owner's feedback on \
             round {k} (the new proposals follow it): {}",
            proposals.join("\n"),
            round.feedback
        )
    });
    owners
        .into_iter()
        .chain(ended)
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Whether `item` has a pick `choice` in `state`, open or answered: its design Agent ran.
#[must_use]
pub(crate) fn has_pick(state: &HudState, item: &ItemId) -> bool {
    state
        .questions
        .values()
        .any(|question| is_pick(question) && question.item() == Some(item))
}

/// The proposal `item`'s taken pick names, 1 first (its option's place in the newest pick
/// `choice` with a taken answer): its local copy is `design_check::proposal_file` of it
/// (3A-U6). None while no pick is taken, or for a pick that names a URL no option holds (a
/// design given by URL, fetched by the check instead).
#[must_use]
pub(crate) fn picked_proposal(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> Option<usize> {
    let (options, answer) = state
        .questions
        .iter()
        .filter(|(_, question)| is_pick(question) && question.item() == Some(item))
        .filter_map(|(id, question)| {
            let Question::Choice { options, .. } = question else {
                return None;
            };
            taken_answer(id, question, inbox).map(|answer| (question.asked_at(), options, answer))
        })
        .max_by_key(|(asked_at, _, _)| asked_at.epoch_millis())
        .map(|(_, options, answer)| (options, answer))?;
    let Ok(PickAnswer::Design(url)) = pick_of(answer) else {
        return None;
    };
    options
        .iter()
        .position(|option| picked_url(option) == Some(url))
        .map(|at| at + 1)
}

/// The taken answer (no note) of `item`'s newest Question of the kind `is_kind` names that
/// has one.
fn newest_answer<'a>(
    state: &'a HudState,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    is_kind: fn(&Question) -> bool,
) -> Option<&'a str> {
    state
        .questions
        .iter()
        .filter(|(_, question)| is_kind(question) && question.item() == Some(item))
        .filter_map(|(id, question)| {
            taken_answer(id, question, inbox).map(|answer| (question.asked_at(), answer))
        })
        .max_by_key(|(asked_at, _)| asked_at.epoch_millis())
        .map(|(_, answer)| answer)
}

/// The history line of a design Agent's `k` proposals in the pick's `round`: from round 2 on
/// it names the round.
#[must_use]
pub(crate) fn proposals_ready(k: usize, round: u32) -> String {
    if round > 1 {
        format!("design: {k} proposals, round {round}")
    } else {
        format!("design: {k} proposals")
    }
}

/// The `next` of an Item whose design Agent gave no proposals, with why.
#[must_use]
pub(crate) fn no_proposals(reason: &str) -> String {
    format!("no proposals: {reason}")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::*;
    use crate::domain::examples::at;
    use crate::domain::{InboxDoc, InboxId, Item, ItemId, QuestionId};

    fn item() -> Item {
        serde_json::from_str(include_str!("../../../fixtures/samples/item.json")).unwrap()
    }

    fn item_id() -> ItemId {
        ItemId::new("acme-demo-101").unwrap()
    }

    fn proposal(title: &str, url: &str) -> Proposal {
        Proposal {
            title: title.to_owned(),
            url: url.to_owned(),
        }
    }

    /// A `PROPOSALS:` block of `count` titled URLs.
    fn block(count: u32) -> String {
        let lines: Vec<String> = (1..=count)
            .map(|k| format!("P{k} https://example.test/p{k}"))
            .collect();
        format!("{PROPOSALS}\n{}", lines.join("\n"))
    }

    #[test]
    fn design_parse_takes_one_to_five_titled_urls() {
        let text = "Drew them.\nPROPOSALS: nope\nPROPOSALS:\nCompact list https://example.test/p1\n\n  Card grid view http://example.test/p2  \n";
        assert_eq!(
            parse(text),
            Some(Ok(vec![
                proposal("Compact list", "https://example.test/p1"),
                proposal("Card grid view", "http://example.test/p2"),
            ]))
        );
        let five = block(5);
        assert_eq!(parse(&five).unwrap().unwrap().len(), 5);
        let earlier =
            "PROPOSALS:\nOld https://example.test/old\nPROPOSALS:\nNew https://example.test/new";
        assert_eq!(
            parse(earlier),
            Some(Ok(vec![proposal("New", "https://example.test/new")])),
            "the lines after the last PROPOSALS: line"
        );
    }

    #[test]
    fn design_parse_refuses_none_six_and_a_line_without_a_url() {
        assert_eq!(parse("Drew them.\nPR: https://x/1"), None, "no block");
        assert_eq!(
            parse("PROPOSALS:\n\n"),
            Some(Err("no proposal line".to_owned()))
        );
        let six = block(6);
        assert_eq!(parse(&six), Some(Err("more than 5 proposals".to_owned())));
        for line in [
            "Compact list",
            "Compact list ftp://example.test/p1",
            "Compact list https://",
            "https://example.test/p1 is the one",
        ] {
            assert_eq!(
                parse(&format!("PROPOSALS:\n{line}")),
                Some(Err("a line without a URL".to_owned())),
                "{line}"
            );
        }
        assert_eq!(
            parse("PROPOSALS:\nhttps://example.test/p1"),
            Some(Err("a line without a title".to_owned()))
        );
    }

    #[test]
    fn the_existing_option_picked_as_text_is_not_a_url() {
        assert_eq!(route_of(EXISTING), Err(NOT_A_URL));
        assert_eq!(route_of("the blue one"), Err(NOT_A_URL));
        assert_eq!(route_of(""), Err(NOT_A_URL));
        assert_eq!(route_of(&format!(" {GENERATE} ")), Ok(Route::Generate));
        assert_eq!(route_of(&OWN_DESIGN.to_uppercase()), Ok(Route::OwnDesign));
        assert_eq!(
            route_of(" https://example.test/figma "),
            Ok(Route::Existing("https://example.test/figma".to_owned()))
        );
    }

    /// The route reads an Existing URL as the pick does: the answer's last word.
    #[test]
    fn the_route_reads_the_url_as_the_last_word() {
        assert_eq!(
            route_of("here: https://example.test/figma"),
            Ok(Route::Existing("https://example.test/figma".to_owned()))
        );
        assert_eq!(route_of("https://example.test/figma later"), Err(NOT_A_URL));
    }

    #[test]
    fn the_route_without_generate_offers_two_options() {
        let now = at("2026-11-06T12:00:00.000Z");
        let without = route_choice_offering(&item(), &item_id(), false, &now);
        assert_eq!(without.options(), [EXISTING, OWN_DESIGN]);
        assert!(is_route(&without));
        let with = route_choice(&item(), &item_id(), &now);
        assert_eq!(with.options(), [GENERATE, EXISTING, OWN_DESIGN]);
        assert_eq!(
            with.text(),
            "Add the export button to the run list: how do we get a design?"
        );
    }

    /// A state holding `questions`, and an inbox holding a taken answer (no note) to each of
    /// `answers`, `(question id, answer)`.
    fn answered(
        questions: Vec<(&str, Question)>,
        answers: &[(&str, &str)],
    ) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
        let state = HudState {
            questions: questions
                .into_iter()
                .map(|(id, question)| (QuestionId::new(id).unwrap(), question))
                .collect(),
            ..HudState::default()
        };
        let inbox = answers
            .iter()
            .enumerate()
            .map(|(k, (id, answer))| {
                let asked = state.questions[&QuestionId::new(*id).unwrap()].asked_at();
                let doc: InboxDoc = serde_json::from_value(json!({
                    "kind": "answer", "question": id, "questionAskedAt": asked.as_str(),
                    "answer": answer, "attachments": [], "at": "2026-11-06T12:05:00.000Z",
                    "doneAt": "2026-11-06T12:05:01.000Z"
                }))
                .unwrap();
                (InboxId::new(format!("a{k}")).unwrap(), doc)
            })
            .collect();
        (state, inbox)
    }

    /// Final review 3 (spec §9.1, §10 rule 1): neither the route card nor the Worker's
    /// `{design}` names the Worker's own design rules, which no Worker has any more.
    #[test]
    fn the_route_and_its_design_name_no_worker_rules() {
        let route = route_choice(&item(), &item_id(), &at("2026-11-06T12:00:00.000Z"));
        for option in route.options() {
            assert!(!option.contains(OLD_OWN_DESIGN), "{option}");
        }
        let route_q = "acme-demo-101-1";
        let own = route.options().last().cloned().unwrap();
        let (state, inbox) = answered(vec![(route_q, route)], &[(route_q, own.as_str())]);
        let value = design_value(&state, &inbox, &item_id()).unwrap();
        assert!(!value.contains(OLD_OWN_DESIGN), "{value}");
    }

    /// An old store's answer with the option text the route card offered before (final
    /// review 3) still routes.
    #[test]
    fn an_old_route_answer_still_routes() {
        assert_eq!(route_of(OLD_OWN_DESIGN), Ok(Route::OwnDesign));
        assert_eq!(
            route_of(&OLD_OWN_DESIGN.to_uppercase()),
            Ok(Route::OwnDesign)
        );
    }

    #[test]
    fn design_value_follows_the_route_and_the_pick() {
        let route = route_choice(&item(), &item_id(), &at("2026-11-06T12:00:00.000Z"));
        let route_q = "acme-demo-101-1";
        let (state, inbox) = answered(
            vec![(route_q, route.clone())],
            &[(route_q, "https://example.test/figma")],
        );
        assert_eq!(
            design_value(&state, &inbox, &item_id()).as_deref(),
            Some("https://example.test/figma")
        );
        let (state, inbox) = answered(vec![(route_q, route.clone())], &[(route_q, OWN_DESIGN)]);
        assert_eq!(
            design_value(&state, &inbox, &item_id()).as_deref(),
            Some(OWN_DESIGN_VALUE)
        );
        let (state, inbox) = answered(vec![(route_q, route.clone())], &[]);
        assert_eq!(design_value(&state, &inbox, &item_id()), None, "open route");

        let pick = pick_choice(
            &item(),
            &item_id(),
            &[
                proposal("Compact", "https://example.test/p1"),
                proposal("Grid", "https://example.test/p2"),
            ],
            1,
            &at("2026-11-06T12:10:00.000Z"),
        );
        assert!(is_pick(&pick));
        assert_eq!(
            pick.options(),
            [
                "Compact https://example.test/p1",
                "Grid https://example.test/p2",
                REVISE_OPTION
            ]
        );
        let pick_q = "acme-demo-101-2";
        let (state, inbox) = answered(
            vec![(route_q, route.clone()), (pick_q, pick.clone())],
            &[(route_q, GENERATE)],
        );
        assert_eq!(
            design_value(&state, &inbox, &item_id()),
            None,
            "no pick yet"
        );
        let (state, inbox) = answered(
            vec![(route_q, route.clone()), (pick_q, pick.clone())],
            &[
                (route_q, GENERATE),
                (pick_q, "Grid https://example.test/p2"),
            ],
        );
        assert_eq!(
            design_value(&state, &inbox, &item_id()).as_deref(),
            Some("https://example.test/p2")
        );
        let (state, inbox) = answered(
            vec![(route_q, route), (pick_q, pick)],
            &[(route_q, GENERATE), (pick_q, "https://example.test/mine")],
        );
        assert_eq!(
            design_value(&state, &inbox, &item_id()).as_deref(),
            Some("https://example.test/mine"),
            "a URL as free text"
        );
    }

    #[test]
    fn the_lines_name_their_reason() {
        assert_eq!(
            no_proposals("no proposal line"),
            "no proposals: no proposal line"
        );
        assert_eq!(proposals_ready(3, 1), "design: 3 proposals");
        assert_eq!(proposals_ready(4, 2), "design: 4 proposals, round 2");
    }

    /// Issue #3: `Revise: <feedback>` asks for new proposals, in any case, whatever URL the
    /// feedback names; a revise with no feedback, and the revise option itself, are no pick.
    #[test]
    fn a_revise_answer_asks_for_new_proposals_with_its_feedback() {
        assert_eq!(
            pick_of("Revise: denser table, no cards"),
            Ok(PickAnswer::Revise("denser table, no cards"))
        );
        assert_eq!(
            pick_of("  revise:like https://example.test/p2 but darker "),
            Ok(PickAnswer::Revise(
                "like https://example.test/p2 but darker"
            ))
        );
        assert_eq!(
            pick_of("REVISE: fewer columns"),
            Ok(PickAnswer::Revise("fewer columns"))
        );
        for refused in [
            "Revise:",
            "Revise:   ",
            REVISE_OPTION,
            "the second one",
            "revise",
        ] {
            assert_eq!(pick_of(refused), Err(NOT_A_PICK), "{refused}");
        }
        assert_eq!(
            pick_of("Grid https://example.test/p2"),
            Ok(PickAnswer::Design("https://example.test/p2"))
        );
        assert_eq!(
            pick_of("https://example.test/mine"),
            Ok(PickAnswer::Design("https://example.test/mine"))
        );
    }

    /// Issue #3: the pick names its round and offers the revise last, after the proposals.
    #[test]
    fn the_pick_names_its_round_and_offers_a_revise_last() {
        let pick = pick_choice(
            &item(),
            &item_id(),
            &[proposal("Dense table", "https://example.test/r2")],
            2,
            &at("2026-11-06T12:30:00.000Z"),
        );
        let Question::Choice { round, options, .. } = &pick else {
            panic!("not a choice: {pick:?}");
        };
        assert_eq!(*round, Some(2));
        assert_eq!(
            options,
            &["Dense table https://example.test/r2", REVISE_OPTION]
        );
        let route = route_choice(&item(), &item_id(), &at("2026-11-06T12:00:00.000Z"));
        assert!(
            matches!(route, Question::Choice { round: None, .. }),
            "{route:?}"
        );
    }

    /// Issue #3: a pick answered `Revise:` ends its round: the Item wants new proposals, the
    /// round's proposals and feedback are kept for the design Agent, and no design is picked;
    /// the next round's pick answered with a proposal picks it, and wants no more.
    #[test]
    fn a_revised_pick_ends_its_round_and_wants_new_proposals() {
        let route = route_choice(&item(), &item_id(), &at("2026-11-06T12:00:00.000Z"));
        let first = pick_choice(
            &item(),
            &item_id(),
            &[
                proposal("Compact", "https://example.test/p1"),
                proposal("Grid", "https://example.test/p2"),
            ],
            1,
            &at("2026-11-06T12:10:00.000Z"),
        );
        let second = pick_choice(
            &item(),
            &item_id(),
            &[proposal("Dense table", "https://example.test/r2")],
            2,
            &at("2026-11-06T12:20:00.000Z"),
        );
        let (route_q, first_q, second_q) =
            ("acme-demo-101-1", "acme-demo-101-2", "acme-demo-101-3");
        let (state, inbox) = answered(
            vec![(route_q, route.clone()), (first_q, first.clone())],
            &[(route_q, GENERATE)],
        );
        assert!(
            !wants_proposals(&state, &inbox, &item_id()),
            "the pick is open"
        );
        assert_eq!(next_round(&state, &inbox, &item_id()), 1);

        let revise = "Revise: denser table, no cards";
        let (state, inbox) = answered(
            vec![(route_q, route.clone()), (first_q, first.clone())],
            &[(route_q, GENERATE), (first_q, revise)],
        );
        assert!(wants_proposals(&state, &inbox, &item_id()));
        let ended = vec![Round {
            proposals: vec![
                proposal("Compact", "https://example.test/p1"),
                proposal("Grid", "https://example.test/p2"),
            ],
            feedback: "denser table, no cards".to_owned(),
        }];
        assert_eq!(rounds(&state, &inbox, &item_id()), ended);
        assert_eq!(next_round(&state, &inbox, &item_id()), 2);
        assert_eq!(design_value(&state, &inbox, &item_id()), None);
        assert_eq!(picked_proposal(&state, &inbox, &item_id()), None);

        let (state, inbox) = answered(
            vec![(route_q, route), (first_q, first), (second_q, second)],
            &[
                (route_q, GENERATE),
                (first_q, revise),
                (second_q, "Dense table https://example.test/r2"),
            ],
        );
        assert!(!wants_proposals(&state, &inbox, &item_id()));
        assert_eq!(rounds(&state, &inbox, &item_id()), ended);
        assert_eq!(
            design_value(&state, &inbox, &item_id()).as_deref(),
            Some("https://example.test/r2")
        );
        assert_eq!(picked_proposal(&state, &inbox, &item_id()), Some(1));
    }

    /// Issue #3: the design Agent's `{answers}` name each ended round's proposals and its
    /// feedback after the owner's answers; with no round they are the answers alone.
    #[test]
    fn the_design_answers_name_each_ended_round() {
        let ended = [
            Round {
                proposals: vec![
                    proposal("Compact", "https://example.test/p1"),
                    proposal("Grid", "https://example.test/p2"),
                ],
                feedback: "denser table, no cards".to_owned(),
            },
            Round {
                proposals: vec![proposal("Dense table", "https://example.test/r2")],
                feedback: "keep the side index".to_owned(),
            },
        ];
        assert_eq!(
            with_rounds("Which form?: A POST form".to_owned(), &[]),
            "Which form?: A POST form"
        );
        assert_eq!(
            with_rounds("Which form?: A POST form".to_owned(), &ended),
            "Which form?: A POST form\n\n\
             Round 1's proposals, which the owner did not pick:\n\
             Compact https://example.test/p1\n\
             Grid https://example.test/p2\n\
             The owner's feedback on round 1 (the new proposals follow it): denser table, no cards\n\n\
             Round 2's proposals, which the owner did not pick:\n\
             Dense table https://example.test/r2\n\
             The owner's feedback on round 2 (the new proposals follow it): keep the side index"
        );
        assert!(
            with_rounds("none".to_owned(), &ended[..1]).starts_with("Round 1's proposals"),
            "no `none` before the rounds"
        );
    }
}
