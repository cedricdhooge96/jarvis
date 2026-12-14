//! A step's prompt (user-flow P4 Task 10, D15): the editable text the user may change ("Edit
//! the full prompt", at most 64 KiB) and the engine's frame around it (the facts, the fence, the
//! result lines, the session lock text), with "Your instructions" under their own heading at the
//! editable text's end. The snapshot never carries a prompt's text; `prompt.get` does
//! ([`view`]).
//!
//! Each agent step's two texts are files of `engine/prompts/`: `<name>.md` is the built-in
//! editable text (no placeholder), `<name>.frame.md` the frame (every placeholder, and one line
//! `{editable}` where the editable text goes). [`compose`] fills the frame in one pass, so no
//! brace of the user's text is ever filled. The rater's, the planner's and the plan reviewer's
//! editable texts are the three whole texts the engine bundled before P4 (`rate.md`
//! with its references under their `## references/<file>` headings), so their meaning holds.

use super::HudState;
use std::borrow::Cow;
use std::collections::BTreeMap;

use thiserror::Error;

use super::flow::{
    self, FlowId, FlowKind, FlowSource, MAX_PROMPT, PromptView, PromptWhich, StepKey, StepOptions,
    StepSettings,
};
use super::flow_step::BuiltInStep;
use super::ids::{InboxId, RepoName};
use super::inbox::InboxDoc;
use super::template::{TemplateError, fill};

/// The heading "Your instructions" go under, at the editable text's end (D15).
pub const INSTRUCTIONS_HEADING: &str = "## Your instructions";

/// The frame's line where the editable text goes (the HUD's editor splits the frame there).
pub const EDITABLE_LINE: &str = "{editable}";

/// The placeholder name of [`EDITABLE_LINE`].
const EDITABLE: &str = "editable";

/// The `repo` word of `prompt.get` for the My defaults scope.
pub const MY_DEFAULTS_SCOPE: &str = "@mine";

/// An agent step whose prompt the user may edit: one text per agent step, two for step 5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PromptStep {
    /// Step 2: the rater.
    Rate,
    /// Step 5: the planner.
    Plan,
    /// Step 5: the plan reviewer.
    PlanReviewer,
    /// Step 4b: the design Agent.
    Design,
    /// Step 7: the Worker.
    Implement,
    /// Step 9: a Claude reviewer.
    Review,
    /// Step 10: the QA author.
    Qa,
    /// Step R1: the Research session.
    Research,
    /// Step B1: the Brainstorm session (it asks B1 to B3 in one session).
    Brainstorm,
    /// Step V1: the quick read of a review item's PR.
    QuickRead,
}

impl PromptStep {
    /// Every agent step with a prompt.
    pub const ALL: [Self; 10] = [
        Self::Rate,
        Self::Plan,
        Self::PlanReviewer,
        Self::Design,
        Self::Implement,
        Self::Review,
        Self::Qa,
        Self::Research,
        Self::Brainstorm,
        Self::QuickRead,
    ];

    /// The prompt `which` of the built-in step `step`; none for a step no agent runs.
    #[must_use]
    pub fn of(step: BuiltInStep, which: PromptWhich) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|prompt| prompt.step() == step && prompt.which() == which)
    }

    /// The step whose settings hold the prompt.
    #[must_use]
    pub fn step(self) -> BuiltInStep {
        match self {
            Self::Rate => BuiltInStep::Rate,
            Self::Plan | Self::PlanReviewer => BuiltInStep::Plan,
            Self::Design => BuiltInStep::Design,
            Self::Implement => BuiltInStep::Implement,
            Self::Review => BuiltInStep::Review,
            Self::Qa => BuiltInStep::Qa,
            Self::Research => BuiltInStep::Investigate,
            Self::Brainstorm => BuiltInStep::Questions,
            Self::QuickRead => BuiltInStep::QuickRead,
        }
    }

    /// Which of its step's prompts it is.
    #[must_use]
    pub fn which(self) -> PromptWhich {
        match self {
            Self::PlanReviewer => PromptWhich::PlanReviewer,
            _ => PromptWhich::Main,
        }
    }

    /// The built-in editable text (`engine/prompts/<name>.md`).
    #[must_use]
    pub fn built_in_text(self) -> &'static str {
        match self {
            Self::Rate => include_str!("../../prompts/rate.md"),
            Self::Plan => include_str!("../../prompts/plan.md"),
            Self::PlanReviewer => include_str!("../../prompts/review-plan.md"),
            Self::Design => include_str!("../../prompts/design.md"),
            Self::Implement => include_str!("../../prompts/worker.md"),
            Self::Review => include_str!("../../prompts/review.md"),
            Self::Qa => include_str!("../../prompts/qa-author.md"),
            Self::Research => include_str!("../../prompts/research.md"),
            Self::Brainstorm => include_str!("../../prompts/brainstorm.md"),
            Self::QuickRead => include_str!("../../prompts/quick-read.md"),
        }
    }

    /// The engine's frame (`engine/prompts/<name>.frame.md`), as `prompt.get` shows it.
    #[must_use]
    pub fn frame_text(self) -> &'static str {
        match self {
            Self::Rate => include_str!("../../prompts/rate.frame.md"),
            Self::Plan => include_str!("../../prompts/plan.frame.md"),
            Self::PlanReviewer => include_str!("../../prompts/review-plan.frame.md"),
            Self::Design => include_str!("../../prompts/design.frame.md"),
            Self::Implement => include_str!("../../prompts/worker.frame.md"),
            Self::Review => include_str!("../../prompts/review.frame.md"),
            Self::Qa => include_str!("../../prompts/qa-author.frame.md"),
            Self::Research => include_str!("../../prompts/research.frame.md"),
            Self::Brainstorm => include_str!("../../prompts/brainstorm.frame.md"),
            Self::QuickRead => include_str!("../../prompts/quick-read.frame.md"),
        }
    }

    /// Whether the step's "Your instructions" go into this prompt: the plan reviewer's takes
    /// none (they are the planner's, and the editor shows them on the planner's tab alone).
    fn takes_instructions(self) -> bool {
        self != Self::PlanReviewer
    }

    /// Whether the frame's task line comes after the editable text (spec §1: the rater's, the
    /// planner's and the plan reviewer's prompts end with their task). Their "Your
    /// instructions" go right after the editable text, before the task; every other prompt
    /// ends with them (D15: "at its end").
    fn task_last(self) -> bool {
        matches!(self, Self::Rate | Self::Plan | Self::PlanReviewer)
    }
}

/// A full prompt over [`MAX_PROMPT`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a full prompt is over 64 KiB")]
pub struct TooLarge;

/// The text an agent step reads at its frame's `{editable}` line: the step's full prompt, else
/// the built-in text. "Your instructions" are [`compose`]'s to place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditableText(String);

impl EditableText {
    /// `text` as a full prompt a doc may set: at most [`MAX_PROMPT`] bytes.
    ///
    /// # Errors
    /// [`TooLarge`] over the limit.
    pub fn new(text: impl Into<String>) -> Result<Self, TooLarge> {
        let text = text.into();
        if text.len() > MAX_PROMPT {
            return Err(TooLarge);
        }
        Ok(Self(text))
    }

    /// What `step` reads under `settings`: its full prompt when one is set and not blank, else
    /// the built-in text, trimmed. A stored text over the limit (a migrated one)
    /// still runs: the limit is the doc's, where a text is set.
    #[must_use]
    pub fn of(step: PromptStep, settings: &StepSettings) -> Self {
        let set = match step.which() {
            PromptWhich::Main => settings.prompt.as_deref(),
            PromptWhich::PlanReviewer => settings.reviewer_prompt.as_deref(),
        };
        let text = set
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| step.built_in_text())
            .trim();
        Self(text.to_owned())
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether `text` (a full prompt) holds a line [`INSTRUCTIONS_HEADING`]: refused, because one
/// place edits each text and the engine adds that heading itself (Ruling R6 of P4).
#[must_use]
pub fn holds_the_heading(text: &str) -> bool {
    text.lines().any(|line| line.trim() == INSTRUCTIONS_HEADING)
}

/// `step`'s "Your instructions" under `settings` as their section (the heading, a blank line,
/// the text trimmed); none when the step takes none or they are blank.
fn instructions_section(step: PromptStep, settings: &StepSettings) -> Option<String> {
    settings
        .instructions
        .as_deref()
        .map(str::trim)
        .filter(|text| step.takes_instructions() && !text.is_empty())
        .map(|text| format!("{INSTRUCTIONS_HEADING}\n\n{text}"))
}

/// The engine's frame of one prompt with its values: the frame's text, every placeholder but
/// `{editable}` given by the step's module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    template: Cow<'static, str>,
    values: BTreeMap<&'static str, String>,
}

impl Frame {
    /// `step`'s frame with no value yet.
    #[must_use]
    pub fn of(step: PromptStep) -> Self {
        Self {
            template: Cow::Borrowed(step.frame_text()),
            values: BTreeMap::new(),
        }
    }

    /// The frame with `{name}` given `value` (a value's braces are never filled).
    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.values.insert(name, value.into());
        self
    }

    /// The frame with its first `from` replaced by `to` (a sentence the step words otherwise,
    /// such as a request Item's first sentence), before the fill.
    #[must_use]
    pub fn replaced(mut self, from: &str, to: &str) -> Self {
        self.template = Cow::Owned(self.template.replacen(from, to, 1));
        self
    }
}

/// The prompt `step`'s agent is given: `frame` filled in one pass, its `{editable}` line the
/// step's [`EditableText`] under `settings`, then its "Your instructions" under their heading
/// at the very end (D15), so no frame text follows them; in a prompt whose task line comes
/// last (the rater's, the planner's), right after the editable text, before the task.
///
/// # Errors
/// [`TemplateError::Missing`] when the frame names a value `frame` lacks.
pub fn compose(
    step: PromptStep,
    settings: &StepSettings,
    frame: &Frame,
) -> Result<String, TemplateError> {
    let mut values = frame.values.clone();
    let text = EditableText::of(step, settings).0;
    let section = instructions_section(step, settings);
    if step.task_last() {
        let editable = match &section {
            Some(section) => format!("{text}\n\n{section}"),
            None => text,
        };
        values.insert(EDITABLE, editable);
        return fill(&frame.template, &values);
    }
    values.insert(EDITABLE, text);
    let filled = fill(&frame.template, &values)?;
    Ok(match section {
        Some(section) => format!("{}\n\n{section}\n", filled.trim_end()),
        None => format!("{}\n", filled.trim_end()),
    })
}

/// The settings `step` has in the first built-in flow of its kind (Feature's for a code step): what a call with
/// no flow at hand reads (the rater bench, a rating with no repository's flow).
#[must_use]
pub fn shipped(step: PromptStep) -> StepSettings {
    let kind = match step {
        PromptStep::Research => FlowKind::Research,
        PromptStep::Brainstorm => FlowKind::Brainstorm,
        PromptStep::QuickRead => FlowKind::ReviewRequest,
        _ => FlowKind::Code,
    };
    flow::built_in_flows()
        .iter()
        .find(|flow| flow.kind == kind)
        .and_then(|flow| flow.steps.get(&step.step()))
        .cloned()
        .unwrap_or_else(|| flow::bare_settings(StepOptions::None))
}

/// Where `prompt.get` reads: a repository's flows, or My defaults (`@mine`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptScope {
    /// The layer under every repository.
    MyDefaults,
    /// One repository.
    Repo(RepoName),
}

impl PromptScope {
    /// The scope `word` names: [`MY_DEFAULTS_SCOPE`], or `owner/name`; none for another word.
    #[must_use]
    pub fn of_word(word: &str) -> Option<Self> {
        if word == MY_DEFAULTS_SCOPE {
            return Some(Self::MyDefaults);
        }
        RepoName::new(word).ok().map(Self::Repo)
    }
}

/// `prompt.get` (D15): the text of the prompt `which` of step `key` in flow `id` at `scope`, the
/// engine's frame and where the text comes from. Without `below` it is the scope's text, exactly
/// as its layer stored it ("Your instructions" never appended), else the layers' under it, else
/// the built-in text (`default`); with `below`, the text the layers under the scope give (what a
/// Reset there goes back to: My defaults' under a repository, the built-in text under My
/// defaults). An own step's prompt has no frame of the engine's: its frame is the one line
/// `{editable}`.
///
/// # Errors
/// Why there is no such prompt (`not_found`): no such flow, no such step, or a step no agent
/// runs.
pub fn view(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    scope: &PromptScope,
    id: &FlowId,
    key: &StepKey,
    which: PromptWhich,
    below: bool,
) -> Result<PromptView, String> {
    let repo = match scope {
        PromptScope::MyDefaults => None,
        PromptScope::Repo(repo) => Some(repo),
    };
    let layers = flow::scope_layers(state, inbox, repo, below);
    let resolved = flow::resolve(id, &layers).ok_or_else(|| format!("there is no flow {id}"))?;
    let step = resolved
        .steps
        .iter()
        .find(|step| step.key == *key)
        .ok_or_else(|| format!("{id} has no step {key}"))?;
    let no_prompt = || format!("step {key} of {id} has no full prompt");
    let (text, source, frame) = match key {
        StepKey::BuiltIn(built_in) => {
            let prompt = PromptStep::of(*built_in, which).ok_or_else(no_prompt)?;
            let (set, source) = match which {
                PromptWhich::Main => (step.settings.prompt.as_deref(), step.sources.prompt),
                PromptWhich::PlanReviewer => (
                    step.settings.reviewer_prompt.as_deref(),
                    step.sources.reviewer_prompt,
                ),
            };
            match set {
                Some(text) => (text.to_owned(), source, prompt.frame_text()),
                None => (
                    prompt.built_in_text().to_owned(),
                    FlowSource::Default,
                    prompt.frame_text(),
                ),
            }
        }
        StepKey::Own(_) if which == PromptWhich::Main => match &step.settings.prompt {
            Some(text) => (text.clone(), step.sources.prompt, EDITABLE_LINE),
            None => (String::new(), FlowSource::Default, EDITABLE_LINE),
        },
        StepKey::Own(_) => return Err(no_prompt()),
    };
    Ok(PromptView {
        editable: text,
        frame: frame.to_owned(),
        source,
    })
}

#[cfg(test)]
mod tests;
