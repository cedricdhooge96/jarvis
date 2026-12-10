//! The design route rules (spec §7, Plan 2C): the design Agent's prompt, the `PROPOSALS:`
//! block its turn ends on, the route `choice` and the pick `choice`, and the `{design}` value
//! a Worker's prompt gets from their answers. The Agent draws its proposals as the artboards of
//! one Design artifact (issue #26): its block names the artifact's URL, then each artboard, and
//! the pick shows the artifact's link once (the `choice`'s `link`) over one option per artboard
//! name; a block and a pick of one artifact per proposal (`<title> <url>` lines, before issue
//! #26) still read. The pick takes a proposal, a design's URL or a `Revise: <feedback>` answer
//! (issue #3): a revise ends the pick's round and starts the design Agent again
//! ([`wants_proposals`]), its `{answers}` naming each earlier round's proposals and feedback
//! ([`rounds`], [`with_rounds`]) and its `{artifact}` the Design artifact the new artboards join
//! ([`artifact_of`]), and its proposals ask the pick of the next round. The Agent's start and
//! the Questions' asking are `rules`' and `answers`'; this module only decides.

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
// `facts`, `issue`, `system`, `answers`, `artifact` (issue #26: the Design artifact of the
// earlier rounds, else none yet) and `copies` (3A-U6: the folder it saves each artboard's page
// in, `design_check::copies_folder` on the clone's host).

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
const NO_ARTBOARD_LINE: &str = "no artboard line";
const ARTBOARD_WITH_URL: &str = "an artboard line with a URL";
const TWO_ARTBOARDS_ALIKE: &str = "two artboards with one name";
const ARTBOARD_NAMED_REVISE: &str = "an artboard named Revise:";

/// The Item's link to the Design artifact of its proposals (issue #26: one link, not one per
/// proposal).
const ARTIFACT_LABEL: &str = "Design proposals";

/// `{artifact}` before any round made a Design artifact (issue #26).
const NO_ARTIFACT_YET: &str = "none yet: start a new one";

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
    /// The Design artifact of the earlier rounds ([`artifact_of`], issue #26), which this
    /// round's artboards join (`{artifact}`); none in the first round.
    pub artifact: Option<&'a str>,
    /// `{copies}`: the folder on the clone's host the Agent saves each artboard's page in, as
    /// `<k>.html` (3A-U6), so the design check reads a local copy.
    pub copies: &'a Path,
    /// Step 4b's settings: its full prompt and "Your instructions" (D15).
    pub step: &'a StepSettings,
}

/// One design proposal of a block from before issue #26: its title and its own artifact's URL.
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

/// The proposals of one design Agent's turn: one round's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Proposals {
    /// One Design artifact with an artboard per proposal (issue #26): its `http(s)` URL and
    /// each artboard's name, in the block's order (the order of their pages in `{copies}`).
    Artboards {
        /// The Design artifact's URL.
        artifact: String,
        /// Each artboard's name, 1 to 5, no two alike.
        names: Vec<String>,
    },
    /// One artifact per proposal: a block, or a pick, from before issue #26.
    Pages(Vec<Proposal>),
}

impl Proposals {
    /// How many proposals the round has.
    #[must_use]
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Artboards { names, .. } => names.len(),
            Self::Pages(pages) => pages.len(),
        }
    }

    /// The pick's options for them, in order: each artboard's name, or each page's
    /// `<title> <url>`.
    #[must_use]
    fn options(&self) -> Vec<String> {
        match self {
            Self::Artboards { names, .. } => names.clone(),
            Self::Pages(pages) => pages.iter().map(Proposal::option).collect(),
        }
    }

    /// The one link the pick's options share: the Design artifact's URL; none for pages.
    #[must_use]
    fn link(&self) -> Option<&str> {
        match self {
            Self::Artboards { artifact, .. } => Some(artifact),
            Self::Pages(_) => None,
        }
    }

    /// The Item's links to them, `(label, url)`: the Design artifact once ([`ARTIFACT_LABEL`]),
    /// or each page under its title.
    #[must_use]
    pub(crate) fn links(&self) -> Vec<(&str, &str)> {
        match self {
            Self::Artboards { artifact, .. } => vec![(ARTIFACT_LABEL, artifact.as_str())],
            Self::Pages(pages) => pages
                .iter()
                .map(|page| (page.title.as_str(), page.url.as_str()))
                .collect(),
        }
    }

    /// The proposals a pick `choice` offered: its `link`'s artboards (its options but
    /// [`REVISE_OPTION`]), or, on a pick with no link, each `<title> <url>` option.
    #[must_use]
    fn of_pick(pick: &Question) -> Self {
        let offered = pick
            .options()
            .iter()
            .filter(|option| option.as_str() != REVISE_OPTION);
        match pick {
            Question::Choice {
                link: Some(artifact),
                ..
            } => Self::Artboards {
                artifact: artifact.clone(),
                names: offered.cloned().collect(),
            },
            _ => Self::Pages(
                offered
                    .filter_map(|option| proposal_of(option).ok())
                    .collect(),
            ),
        }
    }

    /// The lines that name them in a later round's `{answers}`: the Design artifact, then
    /// each artboard's name; or each page's `<title> <url>`.
    #[must_use]
    fn named(&self, k: u32) -> String {
        match self {
            Self::Artboards { artifact, names } => format!(
                "Round {k}'s artboards in the Design artifact {artifact}, which the owner did \
                 not pick:\n{}",
                names.join("\n")
            ),
            Self::Pages(pages) => format!(
                "Round {k}'s proposals, which the owner did not pick:\n{}",
                pages
                    .iter()
                    .map(Proposal::option)
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
        }
    }
}

/// What an answer to the pick `choice` says ([`pick_of`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickAnswer<'a> {
    /// The proposal at this place of the pick's options, 1 first: an artboard's name (in any
    /// case), or an older pick's `<title> <url>` option (or its URL alone).
    Proposal(usize),
    /// A design at this `http(s)` URL that no option holds, as free text (an existing design).
    Url(&'a str),
    /// New proposals, drawn from this feedback (`Revise: <feedback>`, issue #3).
    Revise(&'a str),
}

/// One ended round of the pick (issue #3): the proposals its pick offered and the feedback its
/// `Revise:` answer gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Round {
    /// The proposals the round's pick offered, in its order.
    pub proposals: Proposals,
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
        .with("artifact", artifact_text(input.artifact))
        .with("copies", input.copies.display().to_string());
    prompt::compose(PromptStep::Design, input.step, &frame)
}

/// `{artifact}` (issue #26): the earlier rounds' Design artifact, which this round's artboards
/// join, or [`NO_ARTIFACT_YET`].
fn artifact_text(artifact: Option<&str>) -> String {
    artifact.map_or_else(
        || NO_ARTIFACT_YET.to_owned(),
        |url| {
            format!(
                "{url}, the one of the earlier rounds: add this round's artboards to it beside \
                 the earlier ones, change no earlier artboard, and publish it again at the same \
                 URL"
            )
        },
    )
}

/// The proposals of a design Agent's ended turn: the non-empty lines after its last
/// [`PROPOSALS`] line. Its first line an `http(s)` URL alone: the Design artifact, then one
/// line per artboard with its name, 1 to 5 (issue #26). Else, as before issue #26, each line
/// `<title> <url>` with an `http(s)` URL as its last word, 1 to 5. None: no `PROPOSALS:` line
/// (the no-result path). `Err` names why the block is refused.
#[must_use]
pub(crate) fn parse(last_text: &str) -> Option<Result<Proposals, String>> {
    let lines: Vec<&str> = last_text.lines().map(str::trim).collect();
    let start = lines.iter().rposition(|line| *line == PROPOSALS)?;
    Some(proposals(&lines[start + 1..]).map_err(str::to_owned))
}

/// The proposals of the lines after a `PROPOSALS:` line, blank lines skipped.
fn proposals(lines: &[&str]) -> Result<Proposals, &'static str> {
    let lines: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|line| !line.is_empty())
        .collect();
    match lines.split_first() {
        None => Err(NO_PROPOSAL_LINE),
        Some((first, names)) if is_http_url(first) => artboards(first, names),
        Some(_) if lines.len() > MAX_PROPOSALS => Err(MORE_THAN_FIVE),
        Some(_) => lines
            .into_iter()
            .map(proposal_of)
            .collect::<Result<_, _>>()
            .map(Proposals::Pages),
    }
}

/// The artboards of the Design artifact at `artifact` (issue #26), one per line of `names`:
/// 1 to 5, none with a URL as its last word (a `<title> <url>` line in an artboards block),
/// none starting `Revise:` (the pick would read it as a revise), no two alike in any case.
fn artboards(artifact: &str, names: &[&str]) -> Result<Proposals, &'static str> {
    if names.is_empty() {
        return Err(NO_ARTBOARD_LINE);
    }
    if names.len() > MAX_PROPOSALS {
        return Err(MORE_THAN_FIVE);
    }
    if names.iter().any(|name| picked_url(name).is_some()) {
        return Err(ARTBOARD_WITH_URL);
    }
    if names.iter().any(|name| revise_feedback(name).is_some()) {
        return Err(ARTBOARD_NAMED_REVISE);
    }
    let alike = names.iter().enumerate().any(|(at, name)| {
        names[..at]
            .iter()
            .any(|earlier| earlier.eq_ignore_ascii_case(name))
    });
    if alike {
        return Err(TWO_ARTBOARDS_ALIKE);
    }
    Ok(Proposals::Artboards {
        artifact: artifact.to_owned(),
        names: names.iter().map(|name| (*name).to_owned()).collect(),
    })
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
        link: None,
        lane: None,
        asked_at: now.clone(),
    }
}

/// The pick `choice` "<title>: which design?" of `item` (`item_id`) in its `round` (from 1,
/// [`next_round`]), asked at `now`: one option per artboard name with the Design artifact as
/// its `link` (issue #26), or one `<title> <url>` option per page, then [`REVISE_OPTION`].
#[must_use]
pub(crate) fn pick_choice(
    item: &Item,
    item_id: &ItemId,
    proposals: &Proposals,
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
            .options()
            .into_iter()
            .chain([REVISE_OPTION.to_owned()])
            .collect(),
        notes: None,
        draft: None,
        merge: None,
        clean_up: None,
        setup: None,
        round: Some(round),
        dispute: None,
        link: proposals.link().map(str::to_owned),
        lane: None,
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

/// What `answer` to the pick `choice` `pick` says: `Revise: <feedback>` (trimmed, `Revise:` in
/// any case, some feedback after it) asks for new proposals, whatever URL the feedback holds;
/// else one of its options but [`REVISE_OPTION`] (an artboard's name in any case, issue #26; an
/// older pick's `<title> <url>`) names that proposal, as does an older pick's option's URL; else
/// an `http(s)` URL as the answer's last word names that design.
///
/// # Errors
///
/// [`NOT_A_PICK`] for any other answer: a revise with no feedback, [`REVISE_OPTION`] itself.
pub(crate) fn pick_of<'a>(
    pick: &Question,
    answer: &'a str,
) -> Result<PickAnswer<'a>, &'static str> {
    let answer = answer.trim();
    match revise_feedback(answer) {
        Some("") => return Err(NOT_A_PICK),
        Some(feedback) => return Ok(PickAnswer::Revise(feedback)),
        None => {}
    }
    let offered = || {
        pick.options()
            .iter()
            .filter(|option| option.as_str() != REVISE_OPTION)
            .zip(1..)
    };
    let named = offered().find(|(option, _)| option.trim().eq_ignore_ascii_case(answer));
    if let Some((_, at)) = named {
        return Ok(PickAnswer::Proposal(at));
    }
    let url = picked_url(answer).ok_or(NOT_A_PICK)?;
    Ok(offered()
        .find(|(option, _)| picked_url(option) == Some(url))
        .map_or(PickAnswer::Url(url), |(_, at)| PickAnswer::Proposal(at)))
}

/// The feedback of a `Revise: <feedback>` answer (trimmed; `Revise:` in any case), empty for
/// none; none for any other answer.
fn revise_feedback(answer: &str) -> Option<&str> {
    answer
        .get(..REVISE.len())
        .filter(|lead| lead.eq_ignore_ascii_case(REVISE))
        .and_then(|_| answer.get(REVISE.len()..))
        .map(str::trim)
}

/// The URL a pick answer names: its last word, when that is an `http(s)` URL (an option
/// `<title> <url>`, or a URL as free text).
fn picked_url(answer: &str) -> Option<&str> {
    answer
        .split_whitespace()
        .last()
        .filter(|word| is_http_url(word))
}

/// The design the `pick`'s proposal at `at` (1 first) names: the Design artifact and the
/// artboard's name (issue #26), or an older pick's option's URL.
fn proposal_design(pick: &Question, at: usize) -> Option<String> {
    let option = pick.options().get(at.checked_sub(1)?)?;
    match pick {
        Question::Choice {
            link: Some(artifact),
            ..
        } => Some(format!("{artifact}, its artboard \"{option}\"")),
        _ => picked_url(option).map(str::to_owned),
    }
}

/// The `{design}` of `item` from the taken answers in `inbox` (with no note): the route's
/// Existing URL; [`OWN_DESIGN_VALUE`] for the Worker's own design; for Generate, what the taken
/// pick names: the Design artifact's URL and the picked artboard's name (issue #26), an older
/// pick's proposal's URL, or a URL given as free text. None while the route or the pick has no
/// such answer.
#[must_use]
pub(crate) fn design_value(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> Option<String> {
    match route(state, inbox, item)? {
        Route::Existing(url) => Some(url),
        Route::OwnDesign => Some(OWN_DESIGN_VALUE.to_owned()),
        Route::Generate => {
            let (pick, answer) = newest_answered(state, inbox, item, is_pick)?;
            match pick_of(pick, answer) {
                Ok(PickAnswer::Proposal(at)) => proposal_design(pick, at),
                Ok(PickAnswer::Url(url)) => Some(url.to_owned()),
                Ok(PickAnswer::Revise(_)) | Err(_) => None,
            }
        }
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
    route_of(newest_answered(state, inbox, item, is_route)?.1).ok()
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
            newest_answered(state, inbox, item, is_pick)
                .map(|(pick, answer)| pick_of(pick, answer)),
            Some(Ok(PickAnswer::Revise(_)))
        )
}

/// The ended rounds of `item`'s pick, oldest first (issue #3): each pick `choice` whose taken
/// answer (no note) is a `Revise:` one, with the proposals it offered ([`Proposals::of_pick`])
/// and that feedback. A pick asked again for a refused answer is no round of its own: the
/// refused answer carries its note.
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
            let Ok(PickAnswer::Revise(feedback)) =
                pick_of(question, taken_answer(id, question, inbox)?)
            else {
                return None;
            };
            let round = Round {
                proposals: Proposals::of_pick(question),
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

/// The Design artifact the next round's artboards join (issue #26): the newest ended round's
/// that has one; none before any (or after rounds of one artifact per proposal only).
#[must_use]
pub(crate) fn artifact_of(rounds: &[Round]) -> Option<&str> {
    rounds.iter().rev().find_map(|round| round.proposals.link())
}

/// The design Agent's `{answers}` (issue #3): the owner's `answers` text (`none` when there
/// are none), then each ended round's proposals (its Design artifact and artboard names, issue
/// #26, or its `<title> <url>` lines) and the owner's feedback on them; `answers` alone with no
/// round.
#[must_use]
pub(crate) fn with_rounds(answers: String, rounds: &[Round]) -> String {
    if rounds.is_empty() {
        return answers;
    }
    let owners = (answers != NO_ANSWERS).then_some(answers);
    let ended = rounds.iter().zip(1..).map(|(round, k)| {
        format!(
            "{}\nThe owner's feedback on round {k} (the new proposals follow it): {}",
            round.proposals.named(k),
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
/// `choice` with a taken answer, [`PickAnswer::Proposal`]): its local copy is
/// `design_check::proposal_file` of it (3A-U6), the page the design Agent saved for that
/// artboard. None while no pick is taken, or for a pick that names a URL no option holds (a
/// design given by URL, fetched by the check instead).
#[must_use]
pub(crate) fn picked_proposal(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> Option<usize> {
    let (pick, answer) = newest_answered(state, inbox, item, is_pick)?;
    match pick_of(pick, answer) {
        Ok(PickAnswer::Proposal(at)) => Some(at),
        Ok(PickAnswer::Url(_) | PickAnswer::Revise(_)) | Err(_) => None,
    }
}

/// `item`'s newest Question of the kind `is_kind` names that has a taken answer (no note),
/// with that answer.
fn newest_answered<'a>(
    state: &'a HudState,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    is_kind: fn(&Question) -> bool,
) -> Option<(&'a Question, &'a str)> {
    state
        .questions
        .iter()
        .filter(|(_, question)| is_kind(question) && question.item() == Some(item))
        .filter_map(|(id, question)| {
            taken_answer(id, question, inbox).map(|answer| (question, answer))
        })
        .max_by_key(|(question, _)| question.asked_at().epoch_millis())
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

    /// One artifact per proposal (a block or a pick from before issue #26).
    fn pages(proposals: &[(&str, &str)]) -> Proposals {
        Proposals::Pages(
            proposals
                .iter()
                .map(|(title, url)| proposal(title, url))
                .collect(),
        )
    }

    /// The Design artifact `artifact` with an artboard per name (issue #26).
    fn artboards(artifact: &str, names: &[&str]) -> Proposals {
        Proposals::Artboards {
            artifact: artifact.to_owned(),
            names: names.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    /// The Design artifact of the artboard tests.
    const ARTIFACT: &str = "https://claude.ai/artifact/design-1";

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
            Some(Ok(pages(&[
                ("Compact list", "https://example.test/p1"),
                ("Card grid view", "http://example.test/p2"),
            ])))
        );
        let five = block(5);
        assert_eq!(parse(&five).unwrap().unwrap().len(), 5);
        let earlier =
            "PROPOSALS:\nOld https://example.test/old\nPROPOSALS:\nNew https://example.test/new";
        assert_eq!(
            parse(earlier),
            Some(Ok(pages(&[("New", "https://example.test/new")]))),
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
            parse("PROPOSALS:\nhttps://example.test/p1 \nCompact list https://example.test/p2"),
            Some(Err("an artboard line with a URL".to_owned())),
            "a URL alone first reads as a Design artifact (issue #26)"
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
            &pages(&[
                ("Compact", "https://example.test/p1"),
                ("Grid", "https://example.test/p2"),
            ]),
            1,
            &at("2026-11-06T12:10:00.000Z"),
        );
        assert!(is_pick(&pick));
        assert!(
            matches!(pick, Question::Choice { link: None, .. }),
            "an older pick has no link: {pick:?}"
        );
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
        let pick = pick_choice(
            &item(),
            &item_id(),
            &pages(&[("Grid", "https://example.test/p2")]),
            1,
            &at("2026-11-06T12:10:00.000Z"),
        );
        let pick_of = |answer: &'static str| super::pick_of(&pick, answer);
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
            Ok(PickAnswer::Proposal(1))
        );
        assert_eq!(
            pick_of("https://example.test/mine"),
            Ok(PickAnswer::Url("https://example.test/mine"))
        );
    }

    /// Issue #3: the pick names its round and offers the revise last, after the proposals.
    #[test]
    fn the_pick_names_its_round_and_offers_a_revise_last() {
        let pick = pick_choice(
            &item(),
            &item_id(),
            &pages(&[("Dense table", "https://example.test/r2")]),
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
            &pages(&[
                ("Compact", "https://example.test/p1"),
                ("Grid", "https://example.test/p2"),
            ]),
            1,
            &at("2026-11-06T12:10:00.000Z"),
        );
        let second = pick_choice(
            &item(),
            &item_id(),
            &pages(&[("Dense table", "https://example.test/r2")]),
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
            proposals: pages(&[
                ("Compact", "https://example.test/p1"),
                ("Grid", "https://example.test/p2"),
            ]),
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
                proposals: pages(&[
                    ("Compact", "https://example.test/p1"),
                    ("Grid", "https://example.test/p2"),
                ]),
                feedback: "denser table, no cards".to_owned(),
            },
            Round {
                proposals: pages(&[("Dense table", "https://example.test/r2")]),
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

    /// Issue #26: a block whose first line is a URL alone names one Design artifact, then one
    /// artboard per line, in order (blank lines skipped, each name trimmed).
    #[test]
    fn an_artboards_block_names_the_artifact_then_each_artboard() {
        let text = format!(
            "Drew them on one canvas.\nPROPOSALS:\n{ARTIFACT}\n\nSections with a side index\n  \
             Cards per setting \nOne long form with anchors\n"
        );
        let read = parse(&text).unwrap().unwrap();
        assert_eq!(
            read,
            artboards(
                ARTIFACT,
                &[
                    "Sections with a side index",
                    "Cards per setting",
                    "One long form with anchors"
                ]
            )
        );
        assert_eq!(read.len(), 3);
        assert_eq!(read.links(), [("Design proposals", ARTIFACT)]);
        let five: Vec<String> = (1..=5).map(|k| format!("Board {k}")).collect();
        let block = format!("PROPOSALS:\n{ARTIFACT}\n{}", five.join("\n"));
        assert_eq!(parse(&block).unwrap().unwrap().len(), 5);
    }

    /// Issue #26: an artifact with no artboard line, six artboards, an artboard line that ends
    /// on a URL, one named `Revise:` or two alike (in any case) are refused, each with its
    /// reason.
    #[test]
    fn an_artboards_block_refuses_what_the_pick_could_not_read() {
        let six: Vec<String> = (1..=6).map(|k| format!("Board {k}")).collect();
        for (names, reason) in [
            (String::new(), "no artboard line"),
            (six.join("\n"), "more than 5 proposals"),
            (
                "Cards\nGrid https://example.test/p2".to_owned(),
                "an artboard line with a URL",
            ),
            (
                "Cards\nrevise: a darker one".to_owned(),
                "an artboard named Revise:",
            ),
            (
                "Cards\nGrid\ncards".to_owned(),
                "two artboards with one name",
            ),
        ] {
            assert_eq!(
                parse(&format!("PROPOSALS:\n{ARTIFACT}\n{names}")),
                Some(Err(reason.to_owned())),
                "{names}"
            );
        }
    }

    /// Issue #26: the pick of a Design artifact shows its link once and offers each artboard's
    /// name, then the revise; its round as before.
    #[test]
    fn an_artboards_pick_links_the_artifact_once_and_offers_each_name() {
        let pick = pick_choice(
            &item(),
            &item_id(),
            &artboards(ARTIFACT, &["Cards per setting", "Dense table"]),
            1,
            &at("2026-11-06T12:10:00.000Z"),
        );
        assert!(is_pick(&pick));
        let Question::Choice {
            options,
            link,
            round,
            ..
        } = &pick
        else {
            panic!("not a choice: {pick:?}");
        };
        assert_eq!(link.as_deref(), Some(ARTIFACT));
        assert_eq!(
            options,
            &["Cards per setting", "Dense table", REVISE_OPTION]
        );
        assert_eq!(*round, Some(1));
    }

    /// Issue #26: a pick by an artboard's name (in any case, as typed too) is that proposal by
    /// its place; `{design}` names the Design artifact and the artboard, and its local copy is
    /// the artboard's page. A URL as free text still names that design (the artifact's own URL
    /// too, with no artboard), and a name the pick does not offer is no pick.
    #[test]
    fn a_pick_by_an_artboard_name_names_the_artifact_and_the_artboard() {
        let route = route_choice(&item(), &item_id(), &at("2026-11-06T12:00:00.000Z"));
        let pick = pick_choice(
            &item(),
            &item_id(),
            &artboards(ARTIFACT, &["Cards per setting", "Dense table"]),
            1,
            &at("2026-11-06T12:10:00.000Z"),
        );
        assert_eq!(pick_of(&pick, "Dense table"), Ok(PickAnswer::Proposal(2)));
        assert_eq!(
            pick_of(&pick, "  dense TABLE "),
            Ok(PickAnswer::Proposal(2))
        );
        assert_eq!(pick_of(&pick, ARTIFACT), Ok(PickAnswer::Url(ARTIFACT)));
        assert_eq!(pick_of(&pick, "Grid"), Err(NOT_A_PICK));
        assert_eq!(pick_of(&pick, REVISE_OPTION), Err(NOT_A_PICK));

        let (route_q, pick_q) = ("acme-demo-101-1", "acme-demo-101-2");
        let (state, inbox) = answered(
            vec![(route_q, route.clone()), (pick_q, pick.clone())],
            &[(route_q, GENERATE), (pick_q, "Dense table")],
        );
        assert_eq!(
            design_value(&state, &inbox, &item_id()).as_deref(),
            Some("https://claude.ai/artifact/design-1, its artboard \"Dense table\"")
        );
        assert_eq!(picked_proposal(&state, &inbox, &item_id()), Some(2));
        assert!(!wants_proposals(&state, &inbox, &item_id()));

        let (state, inbox) = answered(
            vec![(route_q, route), (pick_q, pick)],
            &[(route_q, GENERATE), (pick_q, "https://example.test/mine")],
        );
        assert_eq!(
            design_value(&state, &inbox, &item_id()).as_deref(),
            Some("https://example.test/mine")
        );
        assert_eq!(picked_proposal(&state, &inbox, &item_id()), None);
    }

    /// Issue #26: a pick stored before it (one `<title> <url>` option per proposal) still
    /// reads: its option, or its option's URL alone, is that proposal, and `{design}` its URL.
    #[test]
    fn an_older_pick_of_one_artifact_per_proposal_still_reads() {
        let route = route_choice(&item(), &item_id(), &at("2026-11-06T12:00:00.000Z"));
        let stored: Question = serde_json::from_value(json!({
            "kind": "choice", "item": "acme-demo-101",
            "question": "Add the export button to the run list: which design?",
            "recommended": null, "evidence": PICK_EVIDENCE,
            "options": ["Compact https://example.test/p1", "Grid https://example.test/p2",
                REVISE_OPTION],
            "draft": null, "round": 1, "askedAt": "2026-11-06T12:10:00.000Z"
        }))
        .unwrap();
        let (route_q, pick_q) = ("acme-demo-101-1", "acme-demo-101-2");
        for answer in ["Grid https://example.test/p2", "https://example.test/p2"] {
            let (state, inbox) = answered(
                vec![(route_q, route.clone()), (pick_q, stored.clone())],
                &[(route_q, GENERATE), (pick_q, answer)],
            );
            assert_eq!(
                design_value(&state, &inbox, &item_id()).as_deref(),
                Some("https://example.test/p2"),
                "{answer}"
            );
            assert_eq!(
                picked_proposal(&state, &inbox, &item_id()),
                Some(2),
                "{answer}"
            );
        }
    }

    /// Issue #26: a revised round of a Design artifact keeps its artifact and artboards: the
    /// next round's `{answers}` name them and the feedback, and its `{artifact}` is that
    /// artifact, which the new artboards join; before any round, a new one.
    #[test]
    fn a_revised_artboards_round_hands_its_artifact_to_the_next() {
        let route = route_choice(&item(), &item_id(), &at("2026-11-06T12:00:00.000Z"));
        let first = pick_choice(
            &item(),
            &item_id(),
            &artboards(ARTIFACT, &["Compact", "Grid"]),
            1,
            &at("2026-11-06T12:10:00.000Z"),
        );
        let (route_q, first_q) = ("acme-demo-101-1", "acme-demo-101-2");
        let (state, inbox) = answered(
            vec![(route_q, route), (first_q, first)],
            &[
                (route_q, GENERATE),
                (first_q, "Revise: denser table, no cards"),
            ],
        );
        assert!(wants_proposals(&state, &inbox, &item_id()));
        let ended = rounds(&state, &inbox, &item_id());
        assert_eq!(
            ended,
            [Round {
                proposals: artboards(ARTIFACT, &["Compact", "Grid"]),
                feedback: "denser table, no cards".to_owned(),
            }]
        );
        assert_eq!(artifact_of(&ended), Some(ARTIFACT));
        assert_eq!(artifact_of(&[]), None);
        assert_eq!(
            with_rounds("none".to_owned(), &ended),
            "Round 1's artboards in the Design artifact https://claude.ai/artifact/design-1, \
             which the owner did not pick:\n\
             Compact\n\
             Grid\n\
             The owner's feedback on round 1 (the new proposals follow it): denser table, no cards"
        );
        assert_eq!(artifact_text(None), "none yet: start a new one");
        assert_eq!(
            artifact_text(Some(ARTIFACT)),
            "https://claude.ai/artifact/design-1, the one of the earlier rounds: add this \
             round's artboards to it beside the earlier ones, change no earlier artboard, and \
             publish it again at the same URL"
        );
    }
}
