/**
 * Settings' flows (user-flow P4 Task 13; spec §6, §7; boards 3.6, 3.11; D1, D2, D9, D12, D16, D17, D20, D21, D23,
 * D24): each value of each built-in step of each flow as a Settings setting, keyed
 * `flow:<scope>:<flow>:<step>:<field>`, where the scope is a repository (`owner/name`) or My defaults (`@mine`). A
 * field is one of the layer's `StepPatch` fields (on, who decides, model, Your instructions, Run when, If it fails, the
 * step's options), so Reset puts exactly one value back one layer. Step 2 (Rate and ask) is one for every flow of a
 * repository (D2, `shared`): its keys name the flow `shared`.
 *
 * A step's full prompt (and step 5's plan reviewer's) is a value of its own (`prompt`, `reviewerPrompt`, Task 14): the
 * full-prompt editor stages its text, or none (Reset), and the snapshot says only that one is set here. Lists are taken
 * whole (D16): a flow's own steps are one value (`flow:<scope>:<flow>:own`, D13, D14) and a repository's label rules one
 * (`flow:<scope>:labelRules`, D3).
 *
 * A change waits for Apply, which sends one `flows` doc per repository: its whole layer, the newest taken one with the
 * staged values over it, `shared` always carried (a remote doc that left it out would lower the rater). The snapshot
 * carries no prompt text, so each full prompt set at that layer and not staged is read back with `prompt.get` before the
 * doc goes (`PromptFill`); one that cannot be read, or that is over 64 KiB, holds the Apply, never a reset prompt (Ruling
 * R4). A text over its limit (4 KiB for Your instructions and an own step's text, counted in UTF-8 bytes as the engine
 * counts) holds the Apply of its whole layer, with its step named, and stays editable.
 *
 * History's Restore and Import (user-flow P4 Task 15, D1, D23, Ruling R9) stage a repository's whole layer at once
 * (`flow:<repo>:layer`, `WholeLayer`). Import stages the layer the engine's `flows.import` answered (`imported`): Apply
 * sends it with the values staged one by one over it, the full prompts set here read back where it holds none.
 * Restore stages only the mark (`restores` its version's doc) over the layer now: the engine takes that version's whole
 * layer, prompts included, so Apply reads no prompt back for it, and a value staged beside it holds the Apply (the
 * engine would not take it). A new flow's id and an own step's are minted here, `f` or `o` and 12 random characters
 * (Rulings R32, R33): no layer keeps a counter. Pure: no React, no transport.
 */
import type { BuiltInStep } from "../../protocol/generated/BuiltInStep";
import type { ClassLabels } from "../../protocol/generated/ClassLabels";
import type { Decides } from "../../protocol/generated/Decides";
import type { FlowId } from "../../protocol/generated/FlowId";
import type { FlowKind } from "../../protocol/generated/FlowKind";
import type { FlowLayer } from "../../protocol/generated/FlowLayer";
import type { FlowSource } from "../../protocol/generated/FlowSource";
import type { FlowView } from "../../protocol/generated/FlowView";
import type { IfFails } from "../../protocol/generated/IfFails";
import type { LabelRule } from "../../protocol/generated/LabelRule";
import type { ModelChoice } from "../../protocol/generated/ModelChoice";
import type { OwnPoint } from "../../protocol/generated/OwnPoint";
import type { OwnStep } from "../../protocol/generated/OwnStep";
import type { RepoFileView } from "../../protocol/generated/RepoFileView";
import type { RunWhen } from "../../protocol/generated/RunWhen";
import type { StepOptions } from "../../protocol/generated/StepOptions";
import type { StepPatch } from "../../protocol/generated/StepPatch";
import type { StepSettings } from "../../protocol/generated/StepSettings";
import type { StepKey } from "../../protocol/generated/StepKey";
import type { StepView } from "../../protocol/generated/StepView";
import {
  bytesOf,
  emptyFlowPatch,
  emptyLayer,
  emptyPatch,
  fixedDecides,
  fixedRunWhen,
  isBuiltInFlow,
  isBuiltInKey,
  isRequired,
  MAX_INSTRUCTIONS,
  MAX_PROMPT,
  NEEDS,
  newestFlowsDoc,
  ownAllowed,
  resolveFlow,
  reviewWrite,
  scrubPrompts,
  takesIfFails,
} from "../flowLayers";
import type { InboxEntry } from "../../protocol/generated/InboxEntry";
import { mayChangeWhatRuns } from "../role";
import { clockTime } from "../time";
import type { SetupChip } from "../setupCard";
import { STEPS as STEP_WORDS } from "../strip";
import { tierWords } from "../tiers";
import type { SectionId } from "./sections";
import type { Descriptor, Setting, SettingKey, SettingValue } from "./settings";
import { canonicalJson, commandRefusal, setupValueOf } from "./setupRows";
import type { SettingsView } from "./view";

/** My defaults' scope: no repository is named so (a repository's name holds a slash). */
export const MY_DEFAULTS = "@mine";

/** A flow's scope: a repository, or My defaults. */
export type FlowScope = string;

/** The flow name step 2's keys carry: it is one for every flow of a scope (D2). */
export const SHARED = "shared";

/** The values of a step a layer sets one by one (`StepPatch`), in the panel's order (board 3.6's step 9: the switch, who decides, the step's own options, Run when, If it fails, Your instructions last). */
export const STEP_FIELDS = ["on", "decides", "model", "options", "runWhen", "ifFails", "instructions"] as const;
export type StepField = (typeof STEP_FIELDS)[number];

/** A step's full prompts, each a value the full-prompt editor stages (D15): the step's, and step 5's plan reviewer's. */
export const PROMPT_FIELDS = ["prompt", "reviewerPrompt"] as const;
export type PromptField = (typeof PROMPT_FIELDS)[number];

/** Any value of a built-in step a layer sets on its own. */
export type FlowField = StepField | PromptField;

const PREFIX = "flow:";

/** The key of `field` of `step` of `flow` in `scope`; step 2's flow is `shared`. */
export function flowKey(scope: FlowScope, flow: FlowId, step: BuiltInStep, field: FlowField): SettingKey {
  return `${PREFIX}${scope}:${step === "rate" ? SHARED : flow}:${step}:${field}`;
}

/** The key of `flow`'s own steps in `scope` (one list, D16). */
export function ownKey(scope: FlowScope, flow: FlowId): SettingKey {
  return `${PREFIX}${scope}:${flow}:own`;
}

/** The key of `scope`'s label rules (one list, D16). */
export function labelRulesKey(scope: FlowScope): SettingKey {
  return `${PREFIX}${scope}:labelRules`;
}

/** The key of a repository's whole layer, staged by History's Restore or by Import. */
export function layerKey(scope: FlowScope): SettingKey {
  return `${PREFIX}${scope}:layer`;
}

/** The repository a whole-layer key names; null for another key. */
export function layerKeyOf(key: SettingKey): FlowScope | null {
  if (!key.startsWith(PREFIX)) {
    return null;
  }
  const parts = key.slice(PREFIX.length).split(":");
  return parts.length === 2 && parts[1] === "layer" && parts[0] !== "" ? parts[0]! : null;
}

/** A whole layer as the draft stages it: the layer, and the mark of where it came from. */
export type WholeLayer = { layer: FlowLayer; restores?: string; imported?: true };

/** A whole layer as its setting's value: its layer (an imported file's prompts in it) with its mark. */
export function wholeValue(whole: WholeLayer): string {
  return canonicalJson({ layer: whole.layer, ...(whole.restores === undefined ? {} : { restores: whole.restores }), ...(whole.imported ? { imported: true } : {}) });
}

/**
 * Whether two whole layers are one as the snapshot can tell: by their layers with no prompt text, and their marks; a
 * restore by its mark alone (Ruling R9: the engine takes the version's layer, whatever layer the doc carried).
 */
export function sameWhole(left: SettingValue, right: SettingValue): boolean {
  const [a, b] = [wholeOf(left), wholeOf(right)];
  if (a === null || b === null) {
    return a === b;
  }
  if (a.restores !== undefined || b.restores !== undefined) {
    return a.restores === b.restores;
  }
  const scrubbed = (whole: WholeLayer) => wholeValue({ ...whole, layer: scrubPrompts(whole.layer) });
  return scrubbed(a) === scrubbed(b);
}

/** The whole layer a staged value holds; null for another value. */
export function wholeOf(value: SettingValue): WholeLayer | null {
  const parsed = setupValueOf(value) as Partial<WholeLayer> | undefined;
  return parsed !== undefined && typeof parsed === "object" && parsed !== null && typeof parsed.layer === "object" && parsed.layer !== null ? (parsed as WholeLayer) : null;
}

/** Whether `key` names a value of the flow `flow` of `scope` (a step's value or its own steps), not step 2's. */
export function namesFlow(key: SettingKey, scope: FlowScope, flow: FlowId): boolean {
  const step = flowKeyOf(key);
  if (step !== null) {
    return step.scope === scope && step.flow === flow;
  }
  const list = flowListKeyOf(key);
  return list !== null && list.list === "own" && list.scope === scope && list.flow === flow;
}

/** What a list key names: a flow's own steps, or a scope's label rules; null for another key. */
export function flowListKeyOf(key: SettingKey): { scope: FlowScope; list: "own"; flow: FlowId } | { scope: FlowScope; list: "labelRules" } | null {
  if (!key.startsWith(PREFIX)) {
    return null;
  }
  const parts = key.slice(PREFIX.length).split(":");
  if (parts.length === 2 && parts[1] === "labelRules" && parts[0] !== "") {
    return { scope: parts[0]!, list: "labelRules" };
  }
  if (parts.length === 3 && parts[2] === "own" && parts[0] !== "" && parts[1] !== "") {
    return { scope: parts[0]!, list: "own", flow: parts[1]! };
  }
  return null;
}

/** The scope any `flow:` key names (a step's value or a list); null for another key. */
export function flowScopeOf(key: SettingKey): FlowScope | null {
  return flowKeyOf(key)?.scope ?? flowListKeyOf(key)?.scope ?? layerKeyOf(key) ?? null;
}

/** Whether `key` names a full prompt: its text is never in the snapshot. */
export function isPromptKey(key: SettingKey): boolean {
  const field = flowKeyOf(key)?.field;
  return field === "prompt" || field === "reviewerPrompt";
}

/** What a `flow:` key names, split from its end (a repository's name holds no colon); null for another key. */
export function flowKeyOf(key: SettingKey): { scope: FlowScope; flow: FlowId; step: BuiltInStep; field: FlowField } | null {
  if (!key.startsWith(PREFIX)) {
    return null;
  }
  const parts = key.slice(PREFIX.length).split(":");
  if (parts.length < 4) {
    return null;
  }
  const field = [...STEP_FIELDS, ...PROMPT_FIELDS].find((each) => each === parts.at(-1));
  const step = parts.at(-2) as BuiltInStep;
  const flow = parts.at(-3) ?? "";
  const scope = parts.slice(0, -3).join(":");
  return field === undefined || !Object.hasOwn(STEP_WORDS, step) || scope === "" || flow === "" ? null : { scope, flow, step, field };
}

/** The source word of a value set at `scope`: SET HERE in a repository, MY DEFAULT in My defaults. */
export function sourceOfScope(scope: FlowScope): FlowSource {
  return scope === MY_DEFAULTS ? "myDefault" : "setHere";
}

/** The section a scope's settings sit in. */
function sectionOf(scope: FlowScope): SectionId {
  return scope === MY_DEFAULTS ? "myDefaults" : "repositories";
}

/** A scope's flows as the snapshot shows them; none before the first snapshot or for a repository it does not list. */
export function scopeFlows(view: Pick<SettingsView, "flows" | "myDefaults">, scope: FlowScope): readonly FlowView[] {
  if (scope === MY_DEFAULTS) {
    return view.myDefaults?.flows ?? [];
  }
  const wanted = scope.toLowerCase();
  return Object.entries(view.flows).find(([repo]) => repo.toLowerCase() === wanted)?.[1]?.flows ?? [];
}

/** The chip of a value's source (DEFAULT, MY DEFAULT, REPO FILE, SET HERE). */
export const FLOW_CHIPS: Readonly<Record<FlowSource, SetupChip>> = { default: "default", myDefault: "my default", repoFile: "repo file", setHere: "set here" };

/** The chip's words. */
export const FLOW_CHIP_WORDS: Readonly<Record<FlowSource, string>> = { default: "Default", myDefault: "My default", repoFile: "Repo file", setHere: "Set here" };

// ---------------------------------------------------------------------------------------------
// The step list (board 3.6).

/** One group of the step list: its caption, when its steps run where the caption alone does not say, and its steps. */
export type StepGroup = { label: string; note?: string; steps: readonly StepView[] };

/**
 * Each kind's groups (board 3.6: Intake, Plan, Build, Ship, Finish; Research and Brainstorm by board 5.7's steps, D23;
 * the Review request flow by board R.9, each group with when its steps run, as their Run when is fixed).
 */
const GROUPS: Readonly<Record<FlowKind, readonly { label: string; note?: string; steps: readonly BuiltInStep[] }[]>> = {
  code: [
    { label: "Intake", steps: ["issue", "rate", "start", "claim"] },
    { label: "Plan", steps: ["design", "plan"] },
    { label: "Build", steps: ["workspace", "implement", "checks", "review", "qa"] },
    { label: "Ship", steps: ["publish", "follow", "merge"] },
    { label: "Finish", steps: ["afterMerge", "cleanUp"] },
  ],
  research: [
    { label: "Intake", steps: ["issue", "rate", "start", "claim"] },
    { label: "Research", steps: ["investigate", "report"] },
    { label: "Finish", steps: ["cleanUp"] },
  ],
  brainstorm: [
    { label: "Intake", steps: ["start"] },
    { label: "Brainstorm", steps: ["questions", "approaches", "shortDesign"] },
    { label: "Finish", steps: ["cleanUp"] },
  ],
  reviewRequest: [
    { label: "Read", note: "Always", steps: ["quickRead", "sendReview"] },
    { label: "Take over", note: "Runs only on a take-over", steps: ["issue", "workspace", "implement", "checks", "publish"] },
    { label: "Ship", note: "After your approval or a take-over", steps: ["follow", "merge"] },
    { label: "Finish", steps: ["cleanUp"] },
  ],
};

/** `flow`'s steps in its kind's groups, each group with the steps the flow has. */
export function stepGroups(flow: FlowView): StepGroup[] {
  const named = builtInSteps(flow);
  return GROUPS[flow.kind].flatMap(({ label, note, steps }) => {
    const here = steps.flatMap((key) => named.filter((step) => step.key === key));
    return here.length === 0 ? [] : [{ label, ...(note === undefined ? {} : { note }), steps: here }];
  });
}

/** Whether a flow of `kind` shows `+ YOUR STEP` rows: code flows only (D6). */
export function takesOwnSteps(kind: FlowKind): boolean {
  return kind === "code";
}

/** Whether an issue may take a flow of `kind`, so Preview on an issue shows what would run: never the Review request flow's. */
export function takesIssues(kind: FlowKind): boolean {
  return kind !== "reviewRequest";
}

/** Whether + New flow copies a flow of `kind`: the Review request flow is the one of its kind (the engine refuses a copy). */
export function takesCopies(kind: FlowKind): boolean {
  return kind !== "reviewRequest";
}

/** The step after which each of D13's five points sits: after the plan, after implement, before the PR, after CI is green, after the merge. */
export const OWN_POINTS: readonly { point: OwnPoint; after: BuiltInStep; label: string }[] = [
  { point: "afterPlan", after: "plan", label: "after the plan" },
  { point: "afterImplement", after: "implement", label: "after implement" },
  { point: "beforePr", after: "qa", label: "before the PR" },
  { point: "afterCiGreen", after: "follow", label: "after CI is green" },
  { point: "afterMerge", after: "merge", label: "after the merge" },
];

/**
 * A flow's built-in steps: its `steps` without the own steps the engine puts after their points (D14), each named as
 * its flow's kind names it (`stepName`).
 */
export function builtInSteps(flow: Pick<FlowView, "steps" | "kind">): (StepView & { key: BuiltInStep })[] {
  return flow.steps.filter((step): step is StepView & { key: BuiltInStep } => isBuiltInKey(step.key)).map((step) => ({ ...step, name: stepName(flow.kind, step.key) }));
}

/**
 * Board R.9's names of the Review request flow's steps. The built-in steps are shared with the code flows, but here they
 * do less (no issue, no new PR, a follow that only watches), so the code flow's names would say what this flow never does.
 */
const REVIEW_NAMES: Partial<Record<BuiltInStep, string>> = {
  issue: "Issue",
  workspace: "Workspace",
  implement: "Implement",
  publish: "Publish",
  follow: "Follow CI",
};

/** A built-in step's name in a flow of `kind`: the Review request flow's own (board R.9), else the step's (`STEPS`). */
export function stepName(kind: FlowKind, step: BuiltInStep): string {
  return (kind === "reviewRequest" ? REVIEW_NAMES[step] : undefined) ?? STEP_WORDS[step].name;
}

/** Board R.9's short words of when a Review request flow's step runs (its Run when is fixed); null in any other flow. */
export function runWhenLabel(kind: FlowKind, step: BuiltInStep): string | null {
  if (kind !== "reviewRequest") {
    return null;
  }
  switch (fixedRunWhen(kind, step)?.kind) {
    case "takenOver":
      return "on a take-over";
    case "approvedOrTakenOver":
      return "after approval or take-over";
    default:
      return "always";
  }
}

/** The words of "who decides" on its chip: `Auto` (neutral) or `You` (gold), board 3.6. */
export function decidesChip(decides: Decides): "Auto" | "You" {
  return decides === "askMe" ? "You" : "Auto";
}

const CREATION_WORDS = { draftAndConfirm: "Draft and confirm", createAtOnce: "Create at once", noIssue: "No issue" } as const;
const METHOD_WORDS = { squash: "Squash", merge: "Merge commit", rebase: "Rebase" } as const;

/**
 * The Review request flow's lines (board R.9): its take-over steps run on the bot's branch and its follow only watches a
 * PR not taken over, so the code flow's lines would say what this flow never does.
 */
const REVIEW_SUMMARY: Partial<Record<BuiltInStep, string>> = {
  quickRead: "A short read: summary, risk, proposed answer. Kept per head commit.",
  sendReview: "Sends your answer to GitHub, tied to the commit that was read.",
  workspace: "A worktree on the bot's branch.",
  implement: "Make the checks pass. Keep the change the PR makes.",
  checks: "The repository's checks.",
  publish: "Push to the bot's branch. No new PR.",
  follow: "Watch only on a PR not taken over: no fix, no push.",
  cleanUp: "Removes the worktree.",
};

/** The step's one line (board 3.6's middle column): what it does with its values now, in a flow of `kind`. */
export function stepSummary(key: BuiltInStep, settings: StepSettings, kind: FlowKind = "code"): string {
  const { options } = settings;
  const review = kind === "reviewRequest" ? REVIEW_SUMMARY[key] : undefined;
  if (review !== undefined) {
    return review;
  }
  if (kind === "reviewRequest" && options.kind === "merge") {
    return `${METHOD_WORDS[options.method]}. A taken-over PR always asks MERGE?.`;
  }
  switch (options.kind) {
    case "issue":
      return `${CREATION_WORDS[options.creation]}.`;
    case "rate":
      return "Size, risk, questions for you.";
    case "design":
      return options.system === null ? "Design proposals before the plan." : `Design proposals from ${options.system}.`;
    case "plan":
      return `${settings.runWhen.kind === "ratingAsks" ? "When the rating asks for a plan" : "Every Item gets a plan"}. ${options.fields.length} fields, about ${options.wordLimit} words.`;
    case "implement":
      return options.testsFirst ? "Failing test first, then the change." : "The change, then its tests.";
    case "checks":
      return `The repository's checks; ${options.fixRounds} fix rounds.`;
    case "review":
      return options.reviewers.length === 0 ? "No reviewer: the step is skipped." : `${options.reviewers.length} ${options.reviewers.length === 1 ? "reviewer" : "reviewers"}; ${options.fixRounds} fix rounds.`;
    case "follow":
      return `Fix red checks and review comments; conflicts by ${options.conflict}.`;
    case "merge":
      return `${METHOD_WORDS[options.method]} after approvals and green checks.`;
    case "openPr":
      return options.linkedPr === "new" ? "Template, reviewers from the Setup; always a new PR." : "Template, reviewers from the Setup; resumes the issue's linked PR.";
    case "afterMerge":
      return options.cherryPick === null ? "Card to Done, close the issue." : `Card to Done, close the issue, cherry-pick by ${options.cherryPick.field}.`;
    case "none":
      return NONE_SUMMARY[key] ?? "";
  }
}

const NONE_SUMMARY: Partial<Record<BuiltInStep, string>> = {
  start: "You say which work starts.",
  claim: "Assign you, move the card to In progress.",
  workspace: "Worktree, install, files to copy.",
  qa: "Dev server on a port; you test a list.",
  investigate: "Read the code and the issue; no code is written.",
  report: "Findings, evidence and next steps on a REPORT card.",
  questions: "Questions to you, one at a time.",
  approaches: "Two or three approaches; you pick one.",
  shortDesign: "A short design for your Yes.",
  cleanUp: "Remove the worktree and the branch.",
};

/** A model choice in words: none is the engine's choice. */
export function modelWords(model: ModelChoice | null, classes: ClassLabels | null): string | null {
  return model === null ? null : model.kind === "fromRating" ? "From the rating" : tierWords(model.step, classes);
}

/** Step 3's line (D21): the start is the start card's, never the builder's. */
export const START_LINE = "You · each batch's start card; loose work by the Add work switch.";

/** Step 2's line (D2): one value for every flow of the repository. */
export const SHARED_LINE = "Same in every flow.";

/** Step V2's line (design §5.7): Automatic sends the lane's approvals, never a deep review's draft. */
export const SEND_REVIEW_LINE = "A deep review's draft always waits for your press, also on Automatic.";

/** Step 6's line: its values are the Setup's (D2). */
export const WORKSPACE_LINE = "The install and the files to copy are the Setup's.";

/** The steps an agent runs, which take a model. */
const MODEL_STEPS: ReadonlySet<BuiltInStep> = new Set(["design", "plan", "implement", "review", "investigate", "report", "questions", "approaches", "shortDesign", "quickRead"]);

/** The steps an agent reads, which take "Your instructions" (step 2's rater too). */
const INSTRUCTION_STEPS: ReadonlySet<BuiltInStep> = new Set(["rate", ...MODEL_STEPS]);

/**
 * The fields a step's panel edits, in order: step 3 none (D21), a Required step no switch. A fixed "who decides" and a
 * fixed If it fails are fields too, shown read only (`fixedValueOf`, Rulings R7, R8: every step shows the six settings).
 */
export function fieldsOf(step: Pick<StepView, "key" | "required" | "fixedDecides" | "settings">): StepField[] {
  if (step.key === "start") {
    return [];
  }
  return STEP_FIELDS.filter((field) => {
    switch (field) {
      case "on":
        return !step.required;
      case "decides":
        return true;
      case "model":
        return MODEL_STEPS.has(step.key as BuiltInStep);
      case "instructions":
        return INSTRUCTION_STEPS.has(step.key as BuiltInStep);
      case "runWhen":
        return !step.required;
      case "ifFails":
        return true;
      case "options":
        return step.settings.options.kind !== "none";
    }
  });
}

/** What a fixed value's row says (Rulings R7, R8). */
export const FIXED_NOTE = "Fixed for this step";

/**
 * The value the engine runs where `field` of `step` is fixed in a flow of `kind`: its fixed "who decides" (`fixedDecides`),
 * a Review request flow's fixed Run when (`fixedRunWhen`), or Stop for If it fails on a step with no failure path
 * (`takesIfFails`); undefined where the user sets it.
 */
export function fixedValueOf(kind: FlowKind, step: BuiltInStep, field: StepField): Decides | IfFails | RunWhen | undefined {
  if (field === "decides") {
    return fixedDecides(kind, step) ?? undefined;
  }
  if (field === "runWhen") {
    return fixedRunWhen(kind, step) ?? undefined;
  }
  return field === "ifFails" && !takesIfFails(kind, step) ? "stop" : undefined;
}

/** Each field's caption. */
export const FIELD_LABELS: Readonly<Record<FlowField, string>> = {
  prompt: "Full prompt",
  reviewerPrompt: "Plan reviewer's full prompt",
  on: "On",
  decides: "Who decides",
  model: "Model",
  instructions: "Your instructions",
  runWhen: "Run when",
  ifFails: "If it fails",
  options: "Options",
};

/** The caption of a step's options, by their kind. */
const OPTION_LABELS: Readonly<Record<StepOptions["kind"], string>> = {
  none: "Options",
  issue: "Issue creation",
  rate: "Rating",
  design: "Design system",
  plan: "Plan card",
  implement: "Tests first",
  checks: "Fix rounds",
  review: "Review",
  openPr: "Linked PR",
  follow: "Conflicts and other PRs",
  merge: "Merge",
  afterMerge: "Cherry-pick",
};

/**
 * Each built-in step's help (issue #6), opened beside its panel's heading: what the step does, when it runs, and an
 * example, in at most three sentences, as the engine runs it (`flow`, `checks`, `worker`, `publish`, `follow`, `pr_merge`).
 */
export const STEP_HELP: Readonly<Record<BuiltInStep, string>> = {
  issue:
    "Reads the Item's GitHub issue, or makes one from your words when the work starts as a request. Its option says how: draft it for you to confirm, create it at once, or make no issue. Example: describe a bug in a sentence and confirm the drafted issue.",
  rate: "A read-only call rates each Item's size, clarity, novelty, risk and tests, and asks you when something is unclear. The rating picks the Worker's model and effort and whether a plan is needed; this step is the same in every flow. Example: a small, clear fix rated for a light model.",
  start:
    "The start card: you say Yes to the Items a batch would start, and each row says where it starts or why it waits. A loose Item starts once it is rated, unless you held it for your Yes. Example: start 3 of the 5 Items now.",
  claim:
    "Before an issue's first start Jarvis adds you to its assignees and, with a board, moves its card to the in-progress Status. It runs once per batch and never holds the start. Example: issue #12 assigned to you and moved to In Progress.",
  design:
    "When the rating says an Item needs a design, Jarvis asks how to get one: proposals from a design agent, an existing design's URL, or the Worker designs it from the issue. You pick a proposal, and the Worker follows it. Example: three layouts for a new settings page.",
  plan: "A planner agent writes a short work plan, a plan reviewer checks it, and you approve it on the plan card before the Worker starts. By default it runs when the rating asks for a plan. Example: Outcome, Approach, Changes, Not doing, Done when and You decide.",
  workspace:
    "Each Worker works in its own git worktree of the clone, on its own branch, so Items never share files. It copies the Setup's files to copy in first; the install runs with the checks. Example: .env.local copied from your clone.",
  implement:
    "The Worker, a Claude Code session in the background, makes the change in its worktree and commits it; it never pushes or opens a PR. Its built-in prompt asks for a failing test first wherever the repository has tests. Example: a fix for #12 with its test.",
  checks:
    "Jarvis runs the Setup's install and checks on the Worker's commit, in its worktree. A failing check goes back to the same session as a fix round, three times, then once to a fresh session one model up. Example: pnpm lint fails, the Worker fixes it, the checks pass.",
  review:
    "The step's reviewers read the Worker's change before the PR: Claude on the highest model, a command such as codex, or a PR bot on the PR. Findings of a blocking severity go back to the Worker as fix rounds; the others go into the PR body. Example: an Important finding about a missed null check.",
  qa: "With a dev server set up, the Worker serves its commit on a port of its own and a QA card asks you to test it. Without a dev server the step is skipped. Example: open the link, try the Export button, and answer the card.",
  publish:
    "Jarvis pushes the Worker's commit to the Item's own branch, opens the PR with the Worker's text and asks the Setup's reviewers. The Worker never pushes; a refused push blocks the Item. Example: a PR that closes issue #12.",
  follow:
    "Jarvis follows the PR's CI, reviews and conflicts, sends what fails back to the Worker as a fix round, then pushes and answers the review threads. Its options say how a conflict is settled and what happens with PRs Jarvis did not open. Example: a red CI check comes back as a fix round.",
  merge: "Merges the PR by the option's method once it is ready on its head. On Ask me the merge card waits for your Merge now. Example: squash and merge after CI and the review pass.",
  afterMerge:
    "After the merge, a cherry-pick rule can put the change on a release branch: a cherry-pick Worker commits it there and Jarvis opens its PR. Its option says whether that PR merges, asks first, or never merges. Example: Release v2 to release/v2.",
  investigate:
    "A Research session reads the code and the issue in its own worktree and commits nothing. It ends on a report: the question, the findings, the evidence and the next steps. Example: why the export times out on large files.",
  report: "The REPORT card shows the session's report: make an issue for each next step, post it as a comment on the issue, or end with Done. Example: two issues made from its next steps.",
  questions: "A Brainstorm session asks you one question at a time about the subject, each a card you answer; it edits no file. Example: who uses this screen, and how often?",
  approaches: "The session lays out two or three approaches with their notes, and you pick one. Example: a page of its own, or a panel in the existing one.",
  shortDesign:
    "The session writes a short design on the DESIGN card: goal, approach, parts, not doing and open points. Make issues makes one issue per part; Start a Feature flow starts the work. Example: three issues, one per part.",
  quickRead:
    "A read-only call reads the PR at its head and proposes a summary, a risk and an answer. A bot's version bump that the facts admit is read by rule, with no call. Example: a patch bump of serde read as low risk.",
  sendReview:
    "Sends your review of the PR at the head Jarvis read: approve, request changes or comment. On Ask me the Review card waits for your answer. Example: approve a bump after its checks pass.",
  cleanUp:
    "Removes the Worker's worktree and branch once the work is done, never a branch with commits that were not pushed. On Ask me the clean-up card asks you first. Example: the worktree of #12 removed after its merge.",
};

/** Each field's help (issue #6), the same on every step that has it; a step's options say their own (`OPTION_HELP`). */
export const FIELD_HELP: Readonly<Record<Exclude<FlowField, "options">, string>> = {
  prompt: "The whole text the step's agent reads: Jarvis's frame of facts and result lines around the text you may edit. Your instructions go at its end. Example: tell the planner to keep plans under five steps.",
  reviewerPrompt: "The whole text the plan reviewer reads before it approves, doubts or sends a plan back to the planner. Example: ask it to doubt every plan that changes the database.",
  on: "Whether the step runs in this flow. A required step has no switch, and turning off a step that another needs says so. Example: Manual QA off for a library with no screens.",
  decides:
    "Automatic: the step goes on by itself. Ask me: a gold card asks you before its work goes out (the plan, the merge and the clean-up have their own card). Example: Ask me on Open the PR to look before each PR.",
  model: "The model and effort of the step's agent: the engine's choice, the rating's, or one you fix, never above the repository's highest model. Example: opus, high for the plan.",
  instructions: "Your own short text, at most 4 KiB, that the step's agent reads under Your instructions in its prompt. Use it for the repository's habits. Example: use the test helpers in src/test.",
  runWhen:
    "The one condition under which the step runs: always, when the rating asks, a label on the issue, the paths the change touches, a size at least, or a part. Otherwise the step is skipped and says why. Example: Manual QA only when the change touches src/ui/**.",
  ifFails:
    "What the step does once it failed after its fix rounds and its one escalation: Stop (the Item is blocked), Retry once, Ask me on a failure card, or Skip to the next step. Example: Skip for an optional review that may flake.",
};

/** Each step's options' help (issue #6), by their kind; `none` has no row. */
export const OPTION_HELP: Readonly<Partial<Record<StepOptions["kind"], string>>> = {
  issue: "How step 1 makes an issue from your words: draft it for you to confirm, create it at once, or no issue, where your words are the Item. Example: draft and confirm for bugs you describe.",
  rate: "The rater's model, and what a rating may read: the facts Jarvis read, also GitHub's issue, PR and diff, or everything with Bash and the web, which needs your trust in the repository's issues. Example: GitHub, for issues that link their PRs.",
  design: "Where your design system lives, which the design agent's proposals follow. Example: docs/design-system.md.",
  plan: "The fields the plan card shows, in order, and about how many words it holds; a field the planner leaves empty reads none. Example: Quick fix's three fields in 57 words.",
  implement:
    "A switch the step keeps for its Worker; the engine does not read it yet. The built-in prompt asks for a failing test first wherever the repository has tests: change that in the full prompt or in Your instructions.",
  checks:
    "The fix rounds a failing check gets in the same session before its one escalation. Step 8 runs three today and does not read this number yet. Example: 3.",
  review:
    "Who reviews the change, which severities block (their findings go back to the Worker), how many fix rounds they get, and what the reviewers look at first. Example: Claude and codex, blocking on Critical and Important.",
  openPr: "What step 11 does when the rating found the issue's linked PR: continue on it, or always open a new PR on the Item's own branch. Example: a new PR for a quick task.",
  follow: "How the Worker settles a conflict with the default branch, by a merge or a rebase, and what Jarvis does with a PR it did not open: follow it, only merge it, or only show it. Example: rebase, and only show the others.",
  merge: "How the PR merges (squash, merge or rebase) and what a PR that lacks its approvals gets: an ask, a wait, or GitHub's own rules. Example: squash.",
  afterMerge:
    "The cherry-pick rule: a project field, a pattern on its value and a branch template, and whether a cherry-pick PR merges, asks first or never merges. Example: Release matching v(\\d+) onto release/$1.",
};

/** A step's field's help: its options' by their kind, any other field's own. */
export function fieldHelp(field: FlowField, kind: StepOptions["kind"]): string | undefined {
  return field === "options" ? OPTION_HELP[kind] : FIELD_HELP[field];
}

/** The caption of `field` of a step whose options are `kind`. */
export function fieldLabel(field: StepField, kind: StepOptions["kind"]): string {
  return field === "options" ? OPTION_LABELS[kind] : FIELD_LABELS[field];
}

const IF_FAILS_WORDS: Readonly<Record<IfFails, string>> = { stop: "Stop", retry: "Retry", askMe: "Ask me", skip: "Skip" };

/** Run when in words. */
export function runWhenWords(run: RunWhen): string {
  switch (run.kind) {
    case "always":
      return "Always";
    case "ratingAsks":
      return "When the rating asks";
    case "label":
      return `Label is ${run.label}`;
    case "paths":
      return `Paths match ${run.paths.join(", ")}`;
    case "sizeAtLeast":
      return `Size at least ${run.size}`;
    case "part":
      return `Part ${run.part}`;
    case "takenOver":
      return "When you took the PR over";
    case "approvedOrTakenOver":
      return "When you approved the head or took the PR over";
  }
}

/** A field's value in words. */
function valueWords(step: BuiltInStep, field: StepField, value: unknown, classes: ClassLabels | null, kind: FlowKind = "code"): string {
  switch (field) {
    case "on":
      return value === true ? "on" : "off";
    case "decides":
      return value === "askMe" ? "Ask me" : "Automatic";
    case "model":
      return modelWords(value as ModelChoice | null, classes) ?? "the engine's choice";
    case "instructions":
      return typeof value === "string" && value.trim() !== "" ? `${bytesOf(value)} bytes` : "none";
    case "runWhen":
      return runWhenWords(value as RunWhen);
    case "ifFails":
      return IF_FAILS_WORDS[value as IfFails];
    case "options": {
      const options = value as StepOptions;
      return stepSummary(step, { on: true, decides: "automatic", model: null, instructions: null, prompt: null, runWhen: { kind: "always" }, ifFails: "stop", options }, kind);
    }
  }
}

/** How many of `flow`'s values are set at `scope` (board 3.6's header chip "Changed here: <n>"). */
export function changedHere(flow: FlowView, scope: FlowScope): number {
  // A user flow's values are all its own (D24): nothing in it is "changed".
  if (!flow.builtIn) {
    return 0;
  }
  const here = sourceOfScope(scope);
  const values = builtInSteps(flow).reduce((count, step) => count + fieldsOf(step).filter((field) => step.sources[field] === here).length, 0);
  // Each own step set here is a change from the built-in flow, which has none.
  return values + (flow.ownSource === here ? flow.own.length : 0);
}

/**
 * Why `step` may not be off in `flow` while `on` says which steps are on: each on step that needs it, in the words
 * "<step> needs <step>" (`flow::needs`). None for a step nothing on needs.
 */
export function neededBy(flow: Pick<FlowView, "kind" | "steps">, step: BuiltInStep, on: (key: BuiltInStep) => boolean): string[] {
  return builtInSteps(flow).flatMap(({ key }) => (on(key) && (NEEDS[key] ?? []).includes(step) ? [`${stepName(flow.kind, key)} needs ${stepName(flow.kind, step)}`] : []));
}

/** Whether "If it fails: Skip" is offered on `step`: never on a Required step, nor on one an on step needs (D11). */
export function maySkip(flow: Pick<FlowView, "kind" | "steps">, step: BuiltInStep, on: (key: BuiltInStep) => boolean): boolean {
  return !isRequired(flow.kind, step) && neededBy(flow, step, on).length === 0;
}

// ---------------------------------------------------------------------------------------------
// The settings.

/** What D17 keeps at the desktop of a step's values: Your instructions, and step 9's review settings (Ruling R2). */
function desktopOnly(step: BuiltInStep, field: StepField): boolean {
  return field === "instructions" || (step === "review" && field === "options");
}

/**
 * Whether what runs in the flows (Your instructions, the full prompts, step 9, the own steps), a repository's and My
 * defaults' alike, is read only here (D17): on a remote tab, unless the desktop's switch "Paired devices can change
 * commands and instructions" is on (issue #10 and its follow-up, the engine's `remote_edit::judge`).
 */
export function whatRunsLocked(view: Pick<SettingsView, "role" | "gateway">): boolean {
  return !mayChangeWhatRuns(view.role, view.gateway);
}

/** A setting's `help`, where there is one. */
const withHelp = (help: string | undefined): { help?: string } => (help === undefined ? {} : { help });

/** A crumb of a scope's flows, the flow or "every flow" named last. */
function crumbOf(scope: FlowScope, where: string): string {
  return scope === MY_DEFAULTS ? `MY DEFAULTS › FLOWS › ${where}` : `REPOSITORIES › ${scope} › FLOWS › ${where}`;
}

/** The words a key gives with no view: its flow's id, its step's number and name, its field; a list's name. */
export function flowDescriptorOf(key: SettingKey): Descriptor | null {
  const whole = layerKeyOf(key);
  if (whole !== null) {
    return { section: "repositories", crumb: crumbOf(whole, "every flow"), label: WHOLE_LABEL, keywords: ["flow", "history", "import"], fallback: null, show: (value) => wholeWords(value, []) };
  }
  const list = flowListKeyOf(key);
  if (list !== null) {
    return {
      section: sectionOf(list.scope),
      crumb: crumbOf(list.scope, list.list === "own" ? list.flow : "label rules"),
      label: list.list === "own" ? `${list.flow}: your steps` : "Label rules",
      keywords: ["flow", list.list === "own" ? "your step" : "label rule"],
      fallback: null,
      show: (value) => (value === null ? "back one layer" : String(value)),
    };
  }
  const named = flowKeyOf(key);
  if (named === null) {
    return null;
  }
  const { scope, flow, step, field } = named;
  // With no view only a built-in flow's kind is known; the Review request flow is built in alone (no user copy).
  const name = stepName(resolveFlow(flow, [])?.kind ?? "code", step);
  const where = flow === SHARED ? "every flow" : flow;
  return {
    section: sectionOf(scope),
    crumb: crumbOf(scope, where),
    label: `Step ${STEP_WORDS[step].number} ${name}: ${FIELD_LABELS[field]}`,
    keywords: ["flow", "step", name, field],
    fallback: null,
    show: (value) => (value === null ? "back one layer" : String(value)),
  };
}

/**
 * `scope`'s flow settings: each field of each built-in step of each flow (`fieldsOf`), step 2 once (D2), with its value
 * now (as JSON), whether it is set at this scope, its chip, and under it the value of the layer below (what Reset puts
 * back, `fallback`). A remote tab sees Your instructions and step 9's review settings read only (D17, Ruling R2).
 */
export function flowSettingsOf(view: SettingsView, scope: FlowScope): Setting[] {
  const flows = scopeFlows(view, scope);
  const here = sourceOfScope(scope);
  const seen = new Set<SettingKey>();
  const steps = flows.flatMap((flow) =>
    builtInSteps(flow).flatMap((step) => {
      const key = step.key;
      // The value under the scope's own layer is the engine's (Ruling R41: My defaults, the accepted flow file, the built-in).
      const under = step.below?.settings;
      return fieldsOf(step).flatMap((field): Setting[] => {
        const settingKey = flowKey(scope, flow.id, key, field);
        if (seen.has(settingKey)) {
          return [];
        }
        seen.add(settingKey);
        const source = step.sources[field];
        const fallbackValue = under?.[field] ?? null;
        const belowSource: FlowSource = step.below?.sources[field] ?? "default";
        const words = (value: unknown) => valueWords(key, field, value, view.classes, flow.kind);
        const fixed = fixedValueOf(flow.kind, key, field);
        const crumbFlow = key === "rate" ? "every flow" : flow.name;
        return [
          {
            key: settingKey,
            section: sectionOf(scope),
            crumb: scope === MY_DEFAULTS ? `MY DEFAULTS › FLOWS › ${crumbFlow}` : `REPOSITORIES › ${scope} › FLOWS › ${crumbFlow}`,
            label: `${key === "rate" ? "Step" : `${flow.name} step`} ${step.number} ${step.name}: ${fieldLabel(field, step.settings.options.kind)}`,
            // A step's options' help is its own, so Search finds the row by its words; a field's help is every step's.
            keywords: ["flow", "step", flow.name, step.name, FIELD_LABELS[field], ...(field === "options" ? [OPTION_HELP[step.settings.options.kind] ?? ""] : [])],
            ...withHelp(fieldHelp(field, step.settings.options.kind)),
            live: canonicalJson(fixed ?? step.settings[field]),
            fallback: canonicalJson(fallbackValue),
            source: source === here ? "set" : "default",
            show: (value: SettingValue) => (value === null ? `${words(fallbackValue)} (${FLOW_CHIP_WORDS[belowSource].toLowerCase()})` : words(setupValueOf(value))),
            origin: { source: FLOW_CHIPS[source], words: FLOW_CHIP_WORDS[source] },
            fallbackOrigin: { source: FLOW_CHIPS[belowSource], words: FLOW_CHIP_WORDS[belowSource] },
            ...(whatRunsLocked(view) && desktopOnly(key, field) ? { offer: { values: [], useDefault: false } } : {}),
            // A user flow has no layer below its own values (D24): no Reset. A fixed value has none either.
            ...(flow.builtIn && fixed === undefined ? {} : { noReset: true }),
            ...(fixed === undefined ? {} : { fixed: FIXED_NOTE }),
            ...(view.role === "remote" && key === "rate" && field === "options" ? { lowerOnly: true } : {}),
            ...(field === "decides" && reviewWrite(flow.kind, key) ? automaticOffer(view, scope, key, step.settings.decides) : {}),
          },
        ];
      });
    }),
  );
  return [...steps, ...promptSettingsOf(view, scope, seen), ...listSettingsOf(view, scope)];
}

/** Why a Review request flow's write stays Ask me in a scope: what the HUD shows and what Apply says, as one text. */
export const AUTOMATIC_ELSEWHERE = "Stays Ask me here: Automatic is set only on the desktop, in a repository's own layer.";

/** The words that say where Automatic of a Review request flow's write `step` is set, beside the others of its kind. */
function automaticHere(step: BuiltInStep): string {
  const others = (["sendReview", "publish", "follow", "merge"] as const).filter((each) => each !== step).map((each) => stepName("reviewRequest", each));
  return `Automatic is set only here: on the desktop, in this repository's layer. A phone, a flow file and My defaults cannot set it. The same holds for ${others.slice(0, -1).join(", ")} and ${others.at(-1) ?? ""} in this flow.`;
}

/**
 * Who decides of a Review request flow's write (the engine's `flow::REVIEW_WRITES`): every value with its line at the
 * desktop in a repository's layer; Ask me alone in My defaults and on a paired device, which the engine refuses
 * whatever the desktop's switch says. A paired device keeps an Automatic the desktop set: the engine takes a doc that
 * leaves it as it is.
 */
function automaticOffer(view: Pick<SettingsView, "role">, scope: FlowScope, step: BuiltInStep, now: Decides): Pick<Setting, "offer" | "note"> {
  if (scope !== MY_DEFAULTS && view.role === "desktop") {
    return { note: automaticHere(step) };
  }
  const values = [canonicalJson("askMe"), ...(scope !== MY_DEFAULTS && now === "automatic" ? [canonicalJson("automatic")] : [])];
  return { offer: { values, useDefault: true }, note: AUTOMATIC_ELSEWHERE };
}

/** The steps whose agent reads a full prompt (the editable text with the engine's frame, D15). */
export function takesPrompt(step: StepKey): boolean {
  return isBuiltInKey(step) && INSTRUCTION_STEPS.has(step);
}

/** What a full prompt's setting holds while it is set here: a mark, not its text, which no snapshot carries. */
const PROMPT_SET_HERE = canonicalJson({ promptSet: "here" });

/**
 * A full prompt the editor stages: its text, and the text it replaced (`was`, what the editor read at SAVE), so Undo
 * can put that back (the snapshot holds no text). None (null) is Reset.
 */
export function stagedPrompt(text: string, was: string | null): SettingValue {
  return canonicalJson({ text, was });
}

/** A full prompt's staged text: null for Reset, undefined for a value that holds no text (the "set here" mark). */
export function promptTextOf(value: SettingValue): string | null | undefined {
  if (value === null) {
    return null;
  }
  const parsed = setupValueOf(value);
  if (typeof parsed === "string") {
    return parsed;
  }
  return typeof parsed === "object" && parsed !== null && typeof (parsed as { text?: unknown }).text === "string" ? (parsed as { text: string }).text : undefined;
}

/** The text a staged full prompt replaced, where the editor read one; else null. */
export function promptWasOf(value: SettingValue): string | null {
  const parsed = value === null ? null : setupValueOf(value);
  const was = typeof parsed === "object" && parsed !== null ? (parsed as { was?: unknown }).was : null;
  return typeof was === "string" ? was : null;
}

/** A full prompt's value in words: none is the layer below's, a text its size. */
function promptWords(value: SettingValue): string {
  const text = promptTextOf(value);
  if (text === null) {
    return "back one layer";
  }
  return typeof text === "string" ? `a text of ${overWords(text, MAX_PROMPT).split(" of ")[0]}` : "set here";
}

/**
 * Each step's full prompt (and step 5's plan reviewer's) as a setting the full-prompt editor stages: set here or not,
 * never its text (the snapshot has none). Desktop only (D17); a user flow's has no Reset (D24).
 */
function promptSettingsOf(view: SettingsView, scope: FlowScope, seen: Set<SettingKey>): Setting[] {
  const here = sourceOfScope(scope);
  return scopeFlows(view, scope).flatMap((flow) =>
    builtInSteps(flow).flatMap((step) => {
      if (!takesPrompt(step.key)) {
        return [];
      }
      const fields: [PromptField, FlowSource | null][] = [["prompt", step.promptSet], ...(step.key === "plan" ? [["reviewerPrompt", step.reviewerPromptSet] as [PromptField, FlowSource | null]] : [])];
      return fields.flatMap(([field, set]): Setting[] => {
        const settingKey = flowKey(scope, flow.id, step.key, field);
        if (seen.has(settingKey)) {
          return [];
        }
        seen.add(settingKey);
        const source: FlowSource = set ?? "default";
        // Where the text under the scope's own layer comes from, as the engine says (Ruling R41).
        const under: FlowSource = (field === "prompt" ? step.below?.promptSet : step.below?.reviewerPromptSet) ?? "default";
        return [
          {
            key: settingKey,
            section: sectionOf(scope),
            crumb: crumbOf(scope, step.key === "rate" ? "every flow" : flow.name),
            label: `${step.key === "rate" ? "Step" : `${flow.name} step`} ${step.number} ${step.name}: ${FIELD_LABELS[field]}`,
            keywords: ["flow", "step", "prompt", flow.name, step.name],
            help: FIELD_HELP[field],
            live: set === here ? PROMPT_SET_HERE : canonicalJson(null),
            fallback: canonicalJson(null),
            source: set === here ? "set" : "default",
            show: promptWords,
            origin: { source: FLOW_CHIPS[source], words: FLOW_CHIP_WORDS[source] },
            fallbackOrigin: { source: FLOW_CHIPS[under], words: FLOW_CHIP_WORDS[under] },
            ...(whatRunsLocked(view) ? { offer: { values: [], useDefault: false } } : {}),
            ...(flow.builtIn ? {} : { noReset: true }),
          },
        ];
      });
    }),
  );
}

/** A repository's flow file as the engine last read it; none in My defaults, or before the engine read one. */
export function scopeFile(view: Pick<SettingsView, "flows">, scope: FlowScope): RepoFileView | null {
  if (scope === MY_DEFAULTS) {
    return null;
  }
  const wanted = scope.toLowerCase();
  return Object.entries(view.flows).find(([repo]) => repo.toLowerCase() === wanted)?.[1]?.file ?? null;
}

/** A scope's label rules as the snapshot shows them; none in My defaults (its view carries none). */
export function scopeRules(view: Pick<SettingsView, "flows">, scope: FlowScope): { value: LabelRule[]; source: FlowSource } | null {
  if (scope === MY_DEFAULTS) {
    return null;
  }
  const wanted = scope.toLowerCase();
  return Object.entries(view.flows).find(([repo]) => repo.toLowerCase() === wanted)?.[1]?.labelRules ?? null;
}

/** A repository's label rules under its own layer, as the engine says (Ruling R41); none in My defaults. */
function scopeRulesBelow(view: Pick<SettingsView, "flows">, scope: FlowScope): { value: LabelRule[]; source: FlowSource } | null {
  if (scope === MY_DEFAULTS) {
    return null;
  }
  const wanted = scope.toLowerCase();
  return Object.entries(view.flows).find(([repo]) => repo.toLowerCase() === wanted)?.[1]?.labelRulesBelow ?? null;
}

/** The two lists, each a setting taken whole (D16): each code flow's own steps, and a repository's label rules. */
function listSettingsOf(view: SettingsView, scope: FlowScope): Setting[] {
  const here = sourceOfScope(scope);
  const chips = (source: FlowSource) => ({ source: FLOW_CHIPS[source], words: FLOW_CHIP_WORDS[source] });
  const own = scopeFlows(view, scope).flatMap((flow): Setting[] => {
    if (!takesOwnSteps(flow.kind)) {
      return [];
    }
    // The own steps under the scope's own layer, as the engine says (Ruling R41).
    const under = flow.ownBelow;
    return [
      {
        key: ownKey(scope, flow.id),
        section: sectionOf(scope),
        crumb: crumbOf(scope, flow.name),
        label: `${flow.name}: your steps`,
        keywords: ["flow", "your step", "own step", flow.name, ...flow.own.map((step) => step.name)],
        live: canonicalJson(flow.own),
        fallback: canonicalJson(under.value),
        source: flow.ownSource === here ? "set" : "default",
        show: (value) => ownWords(value === null ? under.value : setupValueOf(value)),
        change: (seen, value) => ownChange(seen === null ? under.value : setupValueOf(seen), value === null ? under.value : setupValueOf(value), view.classes),
        origin: chips(flow.ownSource),
        fallbackOrigin: chips(under.source),
        ...(flow.builtIn ? {} : { noReset: true }),
        // D17: a remote tab changes an own step's switch and choices, never what runs, and adds or deletes none: no
        // Use default either, which would put the layer below's list back.
        ...(whatRunsLocked(view) ? { choicesOnly: true, offer: { values: [], useDefault: false } } : {}),
      },
    ];
  });
  const rules = scopeRules(view, scope);
  if (rules === null) {
    return own;
  }
  const lower = scopeRulesBelow(view, scope) ?? { value: [], source: "default" as const };
  const newest = newestFlowsDoc(view.inbox, scope);
  return [
    ...own,
    {
      key: layerKey(scope),
      section: sectionOf(scope),
      crumb: crumbOf(scope, "every flow"),
      label: WHOLE_LABEL,
      keywords: ["flow", "history", "restore", "import"],
      live: newest === null ? null : wholeValue({ layer: newest.layer, ...(newest.restores === undefined ? {} : { restores: newest.restores }), ...(newest.imported === true ? { imported: true as const } : {}) }),
      fallback: null,
      source: newest === null ? "default" : "set",
      show: (value) => wholeWords(value, view.inbox),
      whole: true,
      // D17: a remote tab restores and imports nothing; it changes switches and choices, not what runs.
      ...(view.role === "remote" ? { offer: { values: [], useDefault: false } } : {}),
    },
    {
      key: labelRulesKey(scope),
      section: sectionOf(scope),
      crumb: crumbOf(scope, "label rules"),
      label: "Label rules",
      keywords: ["flow", "label rule", "label", ...rules.value.map((rule) => rule.label)],
      live: canonicalJson(rules.value),
      fallback: canonicalJson(lower.value),
      source: rules.source === here ? "set" : "default",
      show: (value) => labelRulesWords(value === null ? lower.value : setupValueOf(value), flowNamer(view, scope)),
      origin: chips(rules.source),
      fallbackOrigin: chips(lower.source),
    },
  ];
}

/** The caption of a repository's whole layer in the Apply bar. */
export const WHOLE_LABEL = "Flows: every flow and label rule";

/** A whole layer in words: "the version of 09:12", "the imported flow file", or the flows set here as they are. */
export function wholeWords(value: SettingValue, inbox: readonly InboxEntry[]): string {
  const whole = wholeOf(value);
  if (whole === null) {
    return "the default flows";
  }
  if (whole.imported === true) {
    return "the imported flow file";
  }
  if (whole.restores !== undefined) {
    const doc = inbox.find((entry) => entry.id === whole.restores);
    return doc === undefined ? "an earlier version" : `the version of ${clockTime(doc.doneAt ?? doc.at)}`;
  }
  return "the flows set here";
}


/** A list of own steps in words: "Lint, Audit", or "none". */
function ownWords(value: unknown): string {
  const steps = Array.isArray(value) ? (value as OwnStep[]) : [];
  return steps.length === 0 ? "none" : steps.map((step) => step.name).join(", ");
}

/** An own step's values the Apply bar names when one of them changed, in the step panel's words (parity M1). */
const OWN_FIELDS: readonly { label: string; of(step: OwnStep, classes: ClassLabels | null): string }[] = [
  { label: "name", of: (step) => step.name },
  { label: "where it runs", of: (step) => step.point },
  { label: "what it runs", of: (step) => canonicalJson(step.kind) },
  { label: "on", of: (step) => valueWords("checks", "on", step.settings.on, null) },
  { label: "who decides", of: (step) => valueWords("checks", "decides", step.settings.decides, null) },
  { label: "model", of: (step, classes) => valueWords("implement", "model", step.settings.model, classes) },
  { label: "fix rounds", of: (step) => (step.settings.options.kind === "checks" ? String(step.settings.options.fixRounds) : "none") },
  { label: "run when", of: (step) => valueWords("checks", "runWhen", step.settings.runWhen, null) },
  { label: "if it fails", of: (step) => valueWords("checks", "ifFails", step.settings.ifFails, null) },
];

/**
 * The Apply bar's words for a change of an own-step list (parity M1): when the same steps are there and one value of one
 * step changed, "<step>: <value> <from>" → "<to>" ("Lint: who decides Automatic → Ask me"); else none (the names).
 */
function ownChange(seen: unknown, value: unknown, classes: ClassLabels | null): { from: string; to: string } | null {
  const before = Array.isArray(seen) ? (seen as OwnStep[]) : [];
  const after = Array.isArray(value) ? (value as OwnStep[]) : [];
  if (before.length !== after.length || before.some((step, index) => step.id !== after[index]?.id)) {
    return null;
  }
  const diffs = after.flatMap((step, index) => OWN_FIELDS.filter((field) => field.of(before[index]!, classes) !== field.of(step, classes)).map((field) => ({ step, was: before[index]!, field })));
  const [first] = diffs;
  if (first === undefined) {
    return null;
  }
  const more = diffs.length > 1 ? ` (and ${diffs.length - 1} more)` : "";
  return { from: `${first.was.name}: ${first.field.label} ${first.field.of(first.was, classes)}`, to: `${first.field.of(first.step, classes)}${more}` };
}

/** Label rules in words, board 3.6's line: "Label 'bug' → Quick fix", or "none". */
export function labelRulesWords(value: unknown, names: (flow: FlowId) => string): string {
  const rules = Array.isArray(value) ? (value as LabelRule[]) : [];
  return rules.length === 0 ? "none" : rules.map((rule) => `Label '${rule.label}' → ${names(rule.flow)}`).join(", ");
}

/**
 * Whether two values of a full prompt's key are one as the snapshot can tell: both none, or both a text set here (the
 * snapshot says one is set, never which), so a step settles once the engine took it.
 */
export function samePromptValue(left: SettingValue, right: SettingValue): boolean {
  return (left === null) === (right === null);
}

/** Whether two values of a flow key are one: by their JSON, whatever the keys' order. */
export function sameFlowValue(left: SettingValue, right: SettingValue): boolean {
  if (left === null || right === null) {
    return left === right;
  }
  return canonicalJson(setupValueOf(left)) === canonicalJson(setupValueOf(right));
}

/** Why a remote tab's raise of the rater waits: the engine refuses it (`raises_the_rater`). */
const RATER_RAISE = "a remote tab may lower the rater, not raise it";

/** The engine's words for a remote doc that changes what runs (`COMMANDS_AT_THE_DESKTOP`). */
export const AT_THE_DESKTOP = "Your instructions and the review settings change at the desktop";

/** Why a size is over its limit, with its step named: "<n> KiB of 4 KiB". */
function overWords(text: string, limit: number): string {
  const kib = (bytes: number) => `${Math.ceil((bytes / 1024) * 10) / 10} KiB`;
  return `${kib(bytesOf(text))} of ${kib(limit)}`;
}

/** Whether a rater's `then` is above `now`: its model class, its access or the trust tick (the engine's `raises`). */
function raisesTheRater(now: unknown, then: unknown): boolean {
  if (typeof now !== "object" || now === null || typeof then !== "object" || then === null) {
    return false;
  }
  const was = now as Extract<StepOptions, { kind: "rate" }>;
  const is = then as Extract<StepOptions, { kind: "rate" }>;
  const access = ["facts", "github", "full"];
  return is.model.class > was.model.class || access.indexOf(is.access) > access.indexOf(was.access) || (is.trusted && !was.trusted);
}

/**
 * Why a staged value of a flow setting cannot be sent, or null: what a remote tab may not change (D17), Your
 * instructions over 4 KiB, an empty label or paths in Run when, and a remote tab that raises the rater.
 */
export function flowRefusal(setting: Setting, value: SettingValue): string | null {
  const list = flowListKeyOf(setting.key);
  if (list !== null) {
    if (list.list === "labelRules") {
      return value === null ? null : labelRulesRefusal(setupValueOf(value));
    }
    // A Reset puts the layer below's list back: on a remote tab it is checked as that list (D17).
    if (value === null) {
      return setting.choicesOnly === true ? ownRefusal(setupValueOf(setting.live), setupValueOf(setting.fallback), true) : null;
    }
    return ownRefusal(setupValueOf(setting.live), setupValueOf(value), setting.choicesOnly === true);
  }
  const named = flowKeyOf(setting.key);
  if (named === null) {
    return null;
  }
  if (value === null) {
    // A remote tab's Reset of step 2 to a rater above the one set here is a raise the engine refuses.
    return setting.lowerOnly === true && named.step === "rate" && named.field === "options" && raisesTheRater(setupValueOf(setting.live), setupValueOf(setting.fallback)) ? RATER_RAISE : null;
  }
  if (setting.offer !== undefined && setting.offer.values.length === 0) {
    return AT_THE_DESKTOP;
  }
  if (named.field === "decides" && setting.offer !== undefined && !setting.offer.values.includes(value)) {
    return AUTOMATIC_ELSEWHERE;
  }
  const parsed = setupValueOf(value);
  switch (named.field) {
    case "prompt":
    case "reviewerPrompt": {
      const text = promptTextOf(value);
      return typeof text === "string" && bytesOf(text) > MAX_PROMPT ? `the full prompt is ${overWords(text, MAX_PROMPT)}: shorten it to apply` : null;
    }
    case "instructions":
      return typeof parsed === "string" && bytesOf(parsed) > MAX_INSTRUCTIONS ? `Your instructions are ${overWords(parsed, MAX_INSTRUCTIONS)}: shorten them to apply` : null;
    case "runWhen": {
      const run = parsed as RunWhen | undefined;
      if (run?.kind === "label" && run.label.trim() === "") {
        return "name the label";
      }
      if (run?.kind === "paths" && run.paths.every((path) => path.trim() === "")) {
        return "name at least one path";
      }
      if (run?.kind === "part" && run.part.trim() === "") {
        return "name the part";
      }
      return null;
    }
    case "options":
      return setting.lowerOnly === true && named.step === "rate" && raisesTheRater(setupValueOf(setting.live), parsed) ? RATER_RAISE : null;
    default:
      return null;
  }
}

/** What D17 keeps at the desktop of an own step (the pick S1-A): its type, name, point and what it runs; and adding or deleting one. */
export const OWN_AT_THE_DESKTOP = "Type, name, command and point change at the desktop.";

/** An own step's text as the engine bounds it: an agent's text, a gate's question; none for a command or a review. */
export function ownText(step: OwnStep): string | null {
  const { kind } = step;
  return kind.kind === "sessionAgent" || kind.kind === "freshAgent" ? kind.text : kind.kind === "gate" ? kind.question : null;
}

/** Why one own step cannot be sent (the engine's own-step rules, D13): its name, its command, its text, its point. */
export function ownStepRefusal(step: OwnStep): string | null {
  if (step.name.trim() === "") {
    return "name your step";
  }
  if (!ownAllowed(step.point, step.kind.kind)) {
    return `${step.name}: its type cannot run at this point`;
  }
  if (step.kind.kind === "command") {
    const why = step.kind.command.trim() === "" ? "it is empty" : commandRefusal(step.kind.command);
    if (why !== null) {
      return `${step.name}: the command: ${why}`;
    }
  }
  const text = ownText(step);
  if (text !== null && text.trim() === "") {
    return `${step.name}: ${step.kind.kind === "gate" ? "type the question" : "type the agent's text"}`;
  }
  if (text !== null && bytesOf(text) > MAX_INSTRUCTIONS) {
    return `${step.name}: its text is ${overWords(text, MAX_INSTRUCTIONS)}: shorten it to apply`;
  }
  const rule = step.settings.runWhen;
  if (step.point === "afterPlan" && (rule.kind === "paths" || rule.kind === "part")) {
    return `${step.name}: a paths or part rule needs a step after implement`;
  }
  return null;
}

/** Why a staged own-step list cannot be sent: a step's own rule, or on a remote tab a change of what runs (D17). */
function ownRefusal(live: unknown, staged: unknown, remote: boolean): string | null {
  const now = Array.isArray(live) ? (live as OwnStep[]) : [];
  const then = Array.isArray(staged) ? (staged as OwnStep[]) : [];
  if (remote) {
    const same = now.length === then.length && then.every((step, index) => {
      const was = now[index];
      return was !== undefined && was.id === step.id && was.name === step.name && was.point === step.point && canonicalJson(was.kind) === canonicalJson(step.kind);
    });
    return same ? null : `${OWN_AT_THE_DESKTOP} An own step is added or deleted at the desktop.`;
  }
  for (const step of then) {
    const why = ownStepRefusal(step);
    if (why !== null) {
      return why;
    }
  }
  return null;
}

/** Why staged label rules cannot be sent: a rule with no label, a label with two rules. */
function labelRulesRefusal(staged: unknown): string | null {
  const rules = Array.isArray(staged) ? (staged as LabelRule[]) : [];
  const empty = rules.findIndex((rule) => rule.label.trim() === "");
  if (empty >= 0) {
    return `name the label of rule ${empty + 1}`;
  }
  const twice = rules.find((rule, index) => rules.findIndex((each) => each.label.trim().toLowerCase() === rule.label.trim().toLowerCase()) !== index);
  return twice === undefined ? null : `the label '${twice.label}' has two rules: keep one`;
}

// ---------------------------------------------------------------------------------------------
// The doc.

/** One full prompt to read back before a doc goes: the request, and the words that name it. */
export type PromptFill = {
  request: { type: "prompt.get"; repo: string; flow: FlowId; step: StepKey; which: "main" | "planReviewer" };
  what: string;
  /** The flow the text goes into, where it is not the one read (a new flow's copy, D24). */
  into?: FlowId;
};

/** A staged value of a built-in step: its key's parts and the value (null: Reset). */
export type StagedStepValue = { kind: "step"; flow: FlowId; step: BuiltInStep; field: FlowField; value: SettingValue };

/** A staged list, taken whole (D16): a flow's own steps, or the label rules (null: Reset). */
export type StagedListValue = { kind: "own"; flow: FlowId; value: SettingValue } | { kind: "labelRules"; value: SettingValue };

/** A staged flow value. */
export type StagedFlowValue = StagedStepValue | StagedListValue | { kind: "layer"; value: SettingValue };

/**
 * `layer` with `staged` over it: step 2 into `shared`, each other step into its flow's patch (a null value is Reset);
 * a full prompt and step 5's plan reviewer's into their own keys (Ruling R29: a Reset leaves the key out); an own-step
 * list into its flow's patch; the label rules whole.
 */
export function layerWith(base: FlowLayer | null, staged: readonly StagedFlowValue[]): FlowLayer {
  const layer = structuredClone(base ?? emptyLayer());
  for (const entry of staged) {
    if (entry.kind === "layer") {
      continue;
    }
    const parsed = entry.value === null ? null : (setupValueOf(entry.value) as never);
    if (entry.kind === "own") {
      (layer.flows[entry.flow] ??= emptyFlowPatch()).own = parsed;
      continue;
    }
    if (entry.kind === "labelRules") {
      layer.labelRules = parsed;
      continue;
    }
    if (entry.field === "reviewerPrompt") {
      const patch = ((layer.flows[entry.flow] ??= emptyFlowPatch()).steps[entry.step] ??= emptyPatch());
      const text = promptTextOf(entry.value) ?? null;
      if (text === null) {
        delete patch.reviewerPrompt;
      } else {
        patch.reviewerPrompt = text;
      }
      continue;
    }
    if (entry.field === "prompt") {
      const prompt = promptTextOf(entry.value) ?? null;
      if (entry.step === "rate") {
        (layer.shared ??= emptyPatch()).prompt = prompt;
      } else {
        ((layer.flows[entry.flow] ??= emptyFlowPatch()).steps[entry.step] ??= emptyPatch()).prompt = prompt;
      }
      continue;
    }
    const { flow, step, field } = entry;
    let patch: StepPatch;
    if (step === "rate") {
      layer.shared ??= emptyPatch();
      patch = layer.shared;
    } else {
      const flowPatch = (layer.flows[flow] ??= emptyFlowPatch());
      patch = flowPatch.steps[step] ??= emptyPatch();
    }
    (patch as Record<StepField | "prompt", unknown>)[field] = parsed;
  }
  return layer;
}

/** Whether `staged` holds the full prompt `field` of `step` of `flow` (a text or a Reset): that one is not read back. */
function promptStaged(staged: readonly StagedFlowValue[], flow: FlowId, step: BuiltInStep, field: PromptField): boolean {
  return staged.some((each) => each.kind === "step" && each.field === field && each.step === step && (step === "rate" || each.flow === flow));
}

/**
 * The full prompts set at `scope`'s layer that the doc must carry back (the snapshot has no text): each step whose
 * `promptSet` is this layer's, step 2 once, an own step's while its list is in the layer, and step 5's plan reviewer's
 * whose `reviewerPromptSet` is this layer's (its own key, Ruling R29). A prompt the draft stages (a text from the
 * editor, or a Reset) is not read back: the staged value wins.
 */
export function promptFills(flows: readonly FlowView[], scope: FlowScope, layer: FlowLayer, staged: readonly StagedFlowValue[] = []): PromptFill[] {
  const here = sourceOfScope(scope);
  const fills: PromptFill[] = [];
  let shared = false;
  for (const flow of flows) {
    for (const step of flow.steps) {
      const key = step.key;
      if (!isBuiltInKey(key)) {
        if (step.promptSet === here && layer.flows[flow.id]?.own?.some((own) => own.id === key) === true) {
          fills.push({ request: { type: "prompt.get", repo: scope, flow: flow.id, step: key, which: "main" }, what: `${flow.name} step ${step.number} ${step.name}` });
        }
        continue;
      }
      if (step.promptSet === here && !(key === "rate" && shared) && !promptStaged(staged, flow.id, key, "prompt")) {
        shared ||= key === "rate";
        fills.push({ request: { type: "prompt.get", repo: scope, flow: flow.id, step: key, which: "main" }, what: `${key === "rate" ? "" : `${flow.name} `}step ${step.number} ${step.name}` });
      }
      if (step.reviewerPromptSet === here && !promptStaged(staged, flow.id, key, "reviewerPrompt")) {
        fills.push({ request: { type: "prompt.get", repo: scope, flow: flow.id, step: key, which: "planReviewer" }, what: `${flow.name} step ${step.number}'s plan reviewer` });
      }
    }
  }
  return fills;
}

/** `layer` with the prompt `text` read back for `fill` put in its place. */
export function withPrompt(layer: FlowLayer, fill: PromptFill, text: string): FlowLayer {
  const next = structuredClone(layer);
  const { step, which } = fill.request;
  const flow = fill.into ?? fill.request.flow;
  if (!isBuiltInKey(step)) {
    const own = next.flows[flow]?.own?.find((each) => each.id === step);
    if (own !== undefined) {
      own.settings.prompt = text;
    }
    return next;
  }
  if (step === "rate") {
    next.shared ??= emptyPatch();
    next.shared.prompt = text;
    return next;
  }
  const patch = ((next.flows[flow] ??= emptyFlowPatch()).steps[step] ??= emptyPatch());
  if (which === "main") {
    patch.prompt = text;
  } else {
    patch.reviewerPrompt = text;
  }
  return next;
}

/** Whether `layer` keeps the flow `flow`: a built-in flow always; a user flow while the layer names it and does not delete it. */
export function holdsFlow(layer: FlowLayer, flow: FlowId): boolean {
  return isBuiltInFlow(flow) || (flow in layer.flows && !layer.deleted.includes(flow));
}

/** The prompt text `layer` itself holds where `fill` would read one back; null where it holds none. */
export function promptIn(layer: FlowLayer, fill: PromptFill): string | null {
  const { step, which } = fill.request;
  const flow = fill.into ?? fill.request.flow;
  if (!isBuiltInKey(step)) {
    return layer.flows[flow]?.own?.find((each) => each.id === step)?.settings.prompt ?? null;
  }
  const patch = step === "rate" ? layer.shared : layer.flows[flow]?.steps[step];
  if (which === "main") {
    return patch?.prompt ?? null;
  }
  return patch?.reviewerPrompt ?? null;
}

/** Why a full prompt read back cannot go: over 64 KiB, it holds the Apply until its editor shortens it. */
export function readBackRefusal(fill: PromptFill, text: string): string | null {
  return bytesOf(text) > MAX_PROMPT ? `the full prompt of ${fill.what} is ${overWords(text, MAX_PROMPT)}: shorten it in its editor to apply` : null;
}

/** Each text of `layer` over its limit, its step named (the engine's `text_limits` of Your instructions and own texts). */
export function textLimits(layer: FlowLayer, names: (flow: FlowId) => string): string[] {
  const reasons: string[] = [];
  const check = (what: string, patch: StepPatch | undefined) => {
    if (patch?.instructions !== null && patch?.instructions !== undefined && bytesOf(patch.instructions) > MAX_INSTRUCTIONS) {
      reasons.push(`${what}: Your instructions are ${overWords(patch.instructions, MAX_INSTRUCTIONS)}: shorten them to apply`);
    }
  };
  check("Step 2 Rate and ask", layer.shared ?? undefined);
  for (const [flow, patch] of Object.entries(layer.flows)) {
    for (const [step, each] of Object.entries(patch.steps) as [BuiltInStep, StepPatch | undefined][]) {
      check(`${names(flow)} step ${STEP_WORDS[step].number} ${STEP_WORDS[step].name}`, each);
    }
    for (const own of patch.own ?? []) {
      const text = own.kind.kind === "sessionAgent" || own.kind.kind === "freshAgent" ? own.kind.text : own.kind.kind === "gate" ? own.kind.question : null;
      if (text !== null && bytesOf(text) > MAX_INSTRUCTIONS) {
        reasons.push(`${names(flow)} ${own.name}: its text is ${overWords(text, MAX_INSTRUCTIONS)}: shorten it to apply`);
      }
    }
  }
  return reasons;
}

export { inboxFlows } from "../inboxDocs";

/** The staged flow values of `scope` in `draft`-like entries: each step's value, each list. */
export function stagedOf(entries: readonly { key: SettingKey; value: SettingValue }[], scope: FlowScope): StagedFlowValue[] {
  return entries.flatMap(({ key, value }): StagedFlowValue[] => {
    const named = flowKeyOf(key);
    if (named !== null) {
      return named.scope === scope ? [{ kind: "step", flow: named.flow, step: named.step, field: named.field, value }] : [];
    }
    if (layerKeyOf(key) === scope) {
      return [{ kind: "layer", value }];
    }
    const list = flowListKeyOf(key);
    if (list === null || list.scope !== scope) {
      return [];
    }
    return [list.list === "own" ? { kind: "own", flow: list.flow, value } : { kind: "labelRules", value }];
  });
}

/** The whole layer `staged` holds (History's Restore, Import); null with none. */
export function stagedWhole(staged: readonly StagedFlowValue[]): WholeLayer | null {
  const entry = staged.find((each) => each.kind === "layer");
  return entry === undefined ? null : wholeOf(entry.value);
}

/**
 * `repo`'s layer with `staged` over it: its newest taken `flows` doc's, `shared` carried as it is; a staged whole layer
 * in its place.
 */
export function repoLayerWith(view: Pick<SettingsView, "inbox" | "flows" | "myDefaults">, repo: string, staged: readonly StagedFlowValue[]): FlowLayer {
  const now = newestFlowsDoc(view.inbox, repo)?.layer ?? null;
  return layerWith(stagedWhole(staged)?.layer ?? now, staged);
}

/** The name of a flow of `scope`, by its id. */
export function flowNamer(view: Pick<SettingsView, "flows" | "myDefaults">, scope: FlowScope): (flow: FlowId) => string {
  const flows = scopeFlows(view, scope);
  return (flow) => flows.find((each) => each.id === flow)?.name ?? flow;
}

/**
 * Why a scope's staged flow values cannot be sent together, each once: a step off that an on step needs ("<step> needs
 * <step>"), Skip on a step an on step needs, a text over its limit anywhere in the layer the doc writes back.
 */
export function flowLayerRefusals(view: SettingsView, scope: FlowScope, staged: readonly StagedFlowValue[], layer: FlowLayer): string[] {
  const reasons: string[] = [];
  for (const flow of scopeFlows(view, scope)) {
    const valueOf = (key: BuiltInStep, field: StepField): unknown => {
      const entry = staged.find((each) => each.kind === "step" && each.field === field && each.step === key && (key === "rate" || each.flow === flow.id));
      const step = flow.steps.find((each) => each.key === key);
      if (entry === undefined) {
        return step?.settings[field];
      }
      if (entry.value === null) {
        return step?.below?.settings[field];
      }
      return setupValueOf(entry.value);
    };
    const on = (key: BuiltInStep) => valueOf(key, "on") === true;
    for (const { key } of builtInSteps(flow)) {
      const touched = staged.some((each) => each.kind === "layer" || ((each.kind === "own" || each.kind === "step") && each.flow === flow.id) || (each.kind === "step" && each.step === "rate"));
      if (!touched) {
        continue;
      }
      if (!on(key)) {
        for (const why of neededBy(flow, key, on)) {
          reasons.push(`${flow.name}: ${why}: switch ${stepName(flow.kind, key)} on, or the step that needs it off`);
        }
      }
      if (valueOf(key, "ifFails") === "skip" && !maySkip(flow, key, on)) {
        reasons.push(`${flow.name}: ${stepName(flow.kind, key)} cannot be skipped when it fails: it is Required or an on step needs it`);
      }
    }
  }
  reasons.push(...textLimits(layer, flowNamer(view, scope)));
  // Ruling R9: the engine takes a restored version whole, whatever the doc carries, so a value beside it would be lost.
  if (stagedWhole(staged)?.restores !== undefined && staged.some((each) => each.kind !== "layer")) {
    reasons.push("A restore goes alone: discard the other flow changes of this repository, or the restore");
  }
  return [...new Set(reasons)];
}

/** Why a user flow cannot be deleted (D3, Ruling R5): a label rule names it. None for one that can go. */
export function deleteFlowRefusal(flow: Pick<FlowView, "id" | "name">, rules: readonly LabelRule[]): string | null {
  const rule = rules.find((each) => each.flow === flow.id);
  return rule === undefined ? null : `${flow.name} cannot be deleted: the label rule '${rule.label}' names it. Change the rule first.`;
}

/** `repo`'s layer with the user flow `id` deleted (Ruling R5): out of the layer's flows, in its `deleted`. */
export function layerWithoutFlow(view: Pick<SettingsView, "inbox" | "flows" | "myDefaults">, repo: string, id: FlowId): FlowLayer {
  const layer = repoLayerWith(view, repo, []);
  const flows = Object.fromEntries(Object.entries(layer.flows).filter(([each]) => each !== id));
  return { ...layer, flows, deleted: [...new Set([...layer.deleted, id])] };
}

/** The characters of a minted id (Rulings R32, R33). */
const ID_CHARACTERS = "0123456789abcdefghijklmnopqrstuvwxyz";
/** How many random characters follow a minted id's letter. */
const ID_LENGTH = 12;
/** The bytes a character is drawn from: 252 = 7 × 36, so a byte of 252 or more is drawn again and none is more likely. */
const ID_BYTES_BELOW = 252;

/** `prefix` and 12 random characters of 0-9a-z, from `crypto.getRandomValues`. */
function mintedId(prefix: "f" | "o"): string {
  let id = prefix;
  while (id.length <= ID_LENGTH) {
    for (const byte of crypto.getRandomValues(new Uint8Array(16))) {
      if (byte < ID_BYTES_BELOW && id.length <= ID_LENGTH) {
        id += ID_CHARACTERS[byte % ID_CHARACTERS.length];
      }
    }
  }
  return id;
}

/** The id of a new user flow (Ruling R32): `f` and 12 random characters, minted once at + New flow, never changed. */
export function newFlowId(): FlowId {
  return mintedId("f");
}

/** The id of a new own step (Ruling R33): `o` and 12 random characters, as a flow's, so a file and this layer merge by id. */
export function newOwnStepId(): string {
  return mintedId("o");
}

/**
 * `repo`'s layer with a new user flow (D24): a copy of `from`, kind included, under `name`, every value SET HERE (each
 * step's settings whole, no prompt text: the snapshot has none), its own steps too. The layer is the newest taken one.
 */
export function layerWithNewFlow(view: Pick<SettingsView, "inbox" | "flows" | "myDefaults">, repo: string, from: FlowView, name: string): { layer: FlowLayer; id: FlowId; copies: PromptFill[] } {
  const layer = repoLayerWith(view, repo, []);
  const id = newFlowId();
  const steps = Object.fromEntries(
    builtInSteps(from).filter((step) => step.key !== "rate").map((step) => [step.key, { ...structuredClone(step.settings), prompt: null } satisfies StepPatch]),
  );
  layer.flows[id] = { name, kind: from.kind, steps, own: structuredClone(from.own) };
  // The copy is whole (D24): each full prompt of `from` is read back into it.
  const copies = builtInSteps(from).flatMap((step): PromptFill[] => {
    const key = step.key;
    if (key === "rate") {
      return [];
    }
    const read = (which: "main" | "planReviewer", what: string): PromptFill => ({ request: { type: "prompt.get", repo, flow: from.id, step: key, which }, what, into: id });
    return [
      ...(step.promptSet === null ? [] : [read("main", `${from.name} step ${step.number} ${step.name}`)]),
      ...(step.reviewerPromptSet === null ? [] : [read("planReviewer", `${from.name} step ${step.number}'s plan reviewer`)]),
    ];
  });
  return { layer, id, copies };
}
