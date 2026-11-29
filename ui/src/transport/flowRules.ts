/**
 * The fake engine's flows (user-flow P4 Tasks 1 and 13): what the snapshot's `flows` and `myDefaults` carry, the
 * five built-in flows of `fixtures/flows.json` under the newest taken `myDefaults` doc and each repository's newest
 * taken `flows` doc (`model/flowLayers.ts`, the engine's `flow_of`), each as the engine's `ResolvedFlow::view` shows
 * it: no prompt's text. A newest doc is a whole layer, so a doc that leaves a prompt out resets it, as the engine does.
 * `prompt.get` reads a prompt back, with a sample of the engine's frame (`{editable}` marks where the editable text goes,
 * a requirement of Task 10's frame); a doc that breaks a rule of the flows is refused with every reason, one per line
 * (the engine's `flow::refusal`, the rules the HUD can break: own steps by D13, label rules and deleted flows by D3),
 * and a remote device's doc that changes what runs with `COMMANDS_AT_THE_DESKTOP` (D17). `flow.preview` walks a flow
 * on one issue with the engine's verdicts (`previewOf`, the engine's `flow::verdicts` restated over the facts the fake
 * holds: the Item's rating, the issue's labels and the dev server); `flows.history`, `flows.compare` and
 * `flows.export` answer from the taken `flows` docs with `flowFileFake.ts`, the engine's `flow_file` restated. Pure:
 * no transport.
 */
import type { BuiltInStep } from "../protocol/generated/BuiltInStep";
import type { FlowPreview } from "../protocol/generated/FlowPreview";
import type { Rating } from "../protocol/generated/Rating";
import type { RunWhen } from "../protocol/generated/RunWhen";
import type { StepSettings } from "../protocol/generated/StepSettings";
import type { Verdict } from "../protocol/generated/Verdict";
import type { FlowLayer } from "../protocol/generated/FlowLayer";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { MyDefaultsView } from "../protocol/generated/MyDefaultsView";
import type { OwnStepKind } from "../protocol/generated/OwnStepKind";
import type { PromptView } from "../protocol/generated/PromptView";
import type { RepoFlows } from "../protocol/generated/RepoFlows";
import type { StepOptions } from "../protocol/generated/StepOptions";
import {
  belowOf,
  bytesOf,
  emptyLayer,
  fixedDecides,
  flowIds,
  isBuiltInFlow,
  isBuiltInKey,
  isRequired,
  labelRulesOf,
  layersBelow,
  layersOf,
  MAX_INSTRUCTIONS,
  MAX_PROMPT,
  NEEDS,
  takesIfFails,
  newestFlowsDoc,
  newestMyDefaultsDoc,
  ownAllowed,
  resolveAll,
  resolveFlow,
  scrubPrompts,
  viewOfFlow,
  type ResolvedFlow,
  type SourcedLayer,
} from "../model/flowLayers";
import { fileOfLayer, writeFlowFile } from "./flowFileFake";
import { REPO_DEFAULTS } from "../model/repoSettings";
import brainstormFrame from "../../../engine/prompts/brainstorm.frame.md?raw";
import brainstormText from "../../../engine/prompts/brainstorm.md?raw";
import designFrame from "../../../engine/prompts/design.frame.md?raw";
import designText from "../../../engine/prompts/design.md?raw";
import planFrame from "../../../engine/prompts/plan.frame.md?raw";
import planText from "../../../engine/prompts/plan.md?raw";
import qaFrame from "../../../engine/prompts/qa-author.frame.md?raw";
import qaText from "../../../engine/prompts/qa-author.md?raw";
import rateFrame from "../../../engine/prompts/rate.frame.md?raw";
import rateText from "../../../engine/prompts/rate.md?raw";
import researchFrame from "../../../engine/prompts/research.frame.md?raw";
import researchText from "../../../engine/prompts/research.md?raw";
import planReviewerFrame from "../../../engine/prompts/review-plan.frame.md?raw";
import planReviewerText from "../../../engine/prompts/review-plan.md?raw";
import reviewFrame from "../../../engine/prompts/review.frame.md?raw";
import reviewText from "../../../engine/prompts/review.md?raw";
import workerFrame from "../../../engine/prompts/worker.frame.md?raw";
import workerText from "../../../engine/prompts/worker.md?raw";

/** My defaults' scope in a request (`MY_DEFAULTS` of the Settings model). */
const MY_SCOPE = "@mine";
import { STEPS } from "../model/strip";

/**
 * A repository's flows as the snapshot shows them (`flows_of`): the built-in flows under My defaults', the flow file
 * the fake engine holds accepted (`file`) and its own layer, each value with the value under its own layer (Ruling R41).
 */
export function repoFlowsOf(inbox: Iterable<InboxEntry>, repo: string, file: FlowLayer | null = null): RepoFlows {
  const entries = [...inbox];
  const layers = layersOf(entries, repo, file);
  const below = layersBelow(entries, file);
  return {
    flows: resolveAll(layers).map((flow) => viewOfFlow(flow, belowOf(flow.id, flow.kind, below))),
    labelRules: labelRulesOf(layers),
    labelRulesBelow: labelRulesOf(below),
    file: null,
  };
}

/** A repository's flows with no `flows` doc: the five built-in flows, no label rule, no flow file read. */
export function defaultRepoFlows(): RepoFlows {
  return repoFlowsOf([], "");
}

/** My defaults as the snapshot shows them: its flows layer over the built-in flows, its mode, list and bounds. */
export function myDefaultsOf(inbox: Iterable<InboxEntry>): MyDefaultsView {
  const entries = [...inbox];
  const doc = newestMyDefaultsDoc(entries);
  const shown = <T,>(value: T | undefined, fallback: T) => ({ value: value ?? fallback, source: value === undefined ? ({ kind: "default" } as const) : ({ kind: "myDefault" } as const) });
  return {
    flows: resolveAll(layersOf(entries, null)).map((flow) => viewOfFlow(flow, belowOf(flow.id, flow.kind, []))),
    permissionMode: shown(doc?.permissionMode, "safeAuto"),
    allowList: shown(doc?.allowList, []),
    workerFloor: shown(doc?.workerFloor, REPO_DEFAULTS.workerFloor),
    workerCeiling: shown(doc?.workerCeiling, REPO_DEFAULTS.workerCeiling),
  };
}

/** My defaults with no `myDefaults` doc. */
export function defaultMyDefaults(): MyDefaultsView {
  return myDefaultsOf([]);
}

/** A doc as the snapshot carries it: a `flows` or `myDefaults` doc's layer with no prompt text (cut 8). */
export function withoutPrompts(entry: InboxEntry): InboxEntry {
  if (entry.kind === "flows") {
    return { ...entry, layer: scrubPrompts(entry.layer) };
  }
  return entry.kind === "myDefaults" && entry.flows !== undefined ? { ...entry, flows: scrubPrompts(entry.flows) } : entry;
}

/** Each step's built-in prompt as the engine ships it (`engine/prompts/<name>.md`, the editable text, and `<name>.frame.md`; `PromptStep`). */
const BUILT_IN_PROMPTS: Readonly<Partial<Record<BuiltInStep, { text: string; frame: string }>>> = {
  rate: { text: rateText, frame: rateFrame },
  plan: { text: planText, frame: planFrame },
  design: { text: designText, frame: designFrame },
  implement: { text: workerText, frame: workerFrame },
  review: { text: reviewText, frame: reviewFrame },
  qa: { text: qaText, frame: qaFrame },
  investigate: { text: researchText, frame: researchFrame },
  questions: { text: brainstormText, frame: brainstormFrame },
};

/** Step 5's second prompt, the plan reviewer's (`PromptStep::PlanReviewer`). */
const PLAN_REVIEWER_PROMPT = { text: planReviewerText, frame: planReviewerFrame };

/** An own step's frame: its text alone (the engine's `EDITABLE_LINE`). */
const OWN_FRAME = "{editable}";

/**
 * `prompt.get` (the engine's `prompt::view`): the editable text of `step`'s prompt in `repo`'s flow `flow` and where
 * it comes from, its frame beside it; else the engine's reason (no such flow, no such step, no full prompt). No layer sets one: the built-in
 * text, from the default; an own step's empty text. The layers: `repo`'s over My defaults; with `below`, the ones under
 * it (My defaults under a repository, none under My defaults); `@mine` without `below`, My defaults'.
 */
export function promptOf(inbox: Iterable<InboxEntry>, repo: string, flow: string, step: string, which: "main" | "planReviewer", below = false): { view: PromptView } | { why: string } {
  const layers = below ? (repo === MY_SCOPE ? [] : layersOf(inbox, null)) : layersOf(inbox, repo === MY_SCOPE ? null : repo);
  const resolved = resolveFlow(flow, layers);
  if (resolved === null) {
    return { why: `there is no flow ${flow}` };
  }
  const found = resolved.steps.find((each) => each.key === step);
  if (found === undefined) {
    return { why: `${flow} has no step ${step}` };
  }
  const noPrompt = { why: `step ${step} of ${flow} has no full prompt` };
  if (!isBuiltInKey(found.key)) {
    return which === "main" ? { view: { editable: found.settings.prompt ?? "", frame: OWN_FRAME, source: found.settings.prompt === null ? "default" : found.sources.prompt } } : noPrompt;
  }
  const shipped = which === "main" ? BUILT_IN_PROMPTS[found.key] : found.key === "plan" ? PLAN_REVIEWER_PROMPT : undefined;
  if (shipped === undefined) {
    return noPrompt;
  }
  const set = which === "main" ? found.settings.prompt : (found.settings.reviewerPrompt ?? null);
  return { view: set === null ? { editable: shipped.text, frame: shipped.frame, source: "default" } : { editable: set, frame: shipped.frame, source: which === "main" ? found.sources.prompt : found.sources.reviewerPrompt } };
}

/** An own step's kind in the engine's words (`OwnStepKind::word`). */
const KIND_WORDS: Readonly<Record<OwnStepKind["kind"], string>> = {
  command: "a command",
  sessionAgent: "an agent step to the Item's session",
  freshAgent: "an agent step to a fresh session",
  review: "a review",
  gate: "a gate",
};

/** D13's points in the engine's words. */
const POINT_WORDS = { afterPlan: "after the plan", afterImplement: "after implement", beforePr: "before the PR", afterCiGreen: "after CI is green", afterMerge: "after the merge" } as const;

/** Every rule a resolved flow's own steps break: none in a Research or Brainstorm flow (D6), each type at its points (D13). */
function ownRefusals(flow: ResolvedFlow): string[] {
  const reasons = flow.kind !== "code" && flow.own.length > 0 ? [`${flow.id}: a ${flow.kind === "research" ? "Research" : "Brainstorm"} flow takes no own step`] : [];
  for (const own of flow.own) {
    const rule = own.settings.runWhen;
    if ((rule.kind === "paths" || rule.kind === "part") && own.point === "afterPlan") {
      reasons.push(`${flow.id}: ${own.name} cannot run when the change touches ${rule.kind === "paths" ? rule.paths.join(", ") : `the part ${rule.part}`}: a paths or part rule needs a step after implement`);
    }
    if (!ownAllowed(own.point, own.kind.kind)) {
      reasons.push(`${flow.id}: ${own.name} is ${KIND_WORDS[own.kind.kind]}, which cannot run ${POINT_WORDS[own.point]}`);
    }
  }
  return reasons;
}

/**
 * Every rule a resolved flow breaks (the engine's `flow_refusals`): a Required step off, an on step whose need is off, a
 * fixed "who decides" that `touched` (the doc's own layer) changes, an If it fails on a step with no failure path, its
 * own steps'.
 */
function flowRefusals(flow: ResolvedFlow, touched: (step: BuiltInStep) => boolean = () => false): string[] {
  const on = (key: BuiltInStep) => flow.steps.find((step) => step.key === key)?.settings.on === true;
  return [...flow.steps.flatMap(({ key, settings }) => {
    if (!isBuiltInKey(key)) {
      return [];
    }
    const words = `step ${STEPS[key].number} ${STEPS[key].name}`;
    const required = isRequired(flow.kind, key) && !settings.on ? [`${flow.id}: ${words} is Required and cannot be off`] : [];
    const needs = settings.on
      ? (NEEDS[key] ?? []).filter((needed) => flow.steps.some((step) => step.key === needed) && !on(needed)).map((needed) => `${flow.id}: ${words} needs step ${STEPS[needed].number} ${STEPS[needed].name}, which is off`)
      : [];
    const fixed = fixedDecides(flow.kind, key);
    const decides = touched(key) && fixed !== null && settings.decides !== fixed ? [`${flow.id}: who decides ${words} cannot change`] : [];
    const ifFails = settings.ifFails !== "stop" && !takesIfFails(flow.kind, key) ? [`${flow.id}: ${words} has no failure path: its If it fails is Stop`] : [];
    return [...required, ...needs, ...decides, ...ifFails];
  }), ...ownRefusals(flow)];
}

/** The texts of `layer` over their limits (the engine's `text_limits`). */
function textLimits(layer: FlowLayer): string[] {
  const reasons: string[] = [];
  const patches = [
    ...(layer.shared === null ? [] : [["step 2", layer.shared] as const]),
    ...Object.entries(layer.flows).flatMap(([id, patch]) => Object.entries(patch.steps).map(([step, each]) => [`${id} step ${STEPS[step as BuiltInStep].number}`, each] as const)),
  ];
  for (const [what, patch] of patches) {
    if (patch?.instructions !== null && patch?.instructions !== undefined && bytesOf(patch.instructions) > MAX_INSTRUCTIONS) {
      reasons.push(`${what}: Your instructions are over 4 KiB`);
    }
    const reviewer = patch?.reviewerPrompt ?? null;
    if ([patch?.prompt, reviewer].some((text) => typeof text === "string" && bytesOf(text) > MAX_PROMPT)) {
      reasons.push(`${what}: a full prompt is over 64 KiB`);
    }
  }
  for (const [id, patch] of Object.entries(layer.flows)) {
    for (const own of patch.own ?? []) {
      const text = own.kind.kind === "sessionAgent" || own.kind.kind === "freshAgent" ? own.kind.text : own.kind.kind === "gate" ? own.kind.question : null;
      if (text !== null && bytesOf(text) > MAX_INSTRUCTIONS) {
        reasons.push(`${id} ${own.name}: its text is over 4 KiB`);
      }
    }
  }
  return reasons;
}

/**
 * The cherry-pick rules of `layer` (step 14) whose pattern does not compile (the engine's `cherry_pick_patterns`). The
 * engine's dialect is Rust's `regex`; the fake reads a pattern with the browser's, so it refuses at least what both refuse
 * (an unclosed group), in the engine's words.
 */
function cherryPickPatterns(layer: FlowLayer): string[] {
  return Object.entries(layer.flows).flatMap(([id, patch]) => {
    const options = patch.steps.afterMerge?.options;
    if (options?.kind !== "afterMerge" || options.cherryPick === null) {
      return [];
    }
    try {
      new RegExp(options.cherryPick.pattern, "u");
      return [];
    } catch (error) {
      return [`${id}: cherryPick pattern is not a valid pattern: ${error instanceof Error ? error.message : "it does not compile"}`];
    }
  });
}

/** Every reason `layer`, as the newest layer over `below`, breaks a rule of the flows (`flow::refusals`). */
function layerRefusals(layer: FlowLayer, below: readonly SourcedLayer[]): string[] {
  const layers: SourcedLayer[] = [...below, { source: "setHere", layer }];
  const ids = flowIds(layers);
  const rules = labelRulesOf(layers).value;
  const reasons = [
    ...Object.entries(layer.flows).flatMap(([id, patch]) => (isBuiltInFlow(id) && patch.kind !== null ? [`${id}: a built-in flow's kind cannot change`] : [])),
    // D3: a built-in flow is only reset; a label rule names a flow that is there; a flow a rule names stays.
    ...layer.deleted.flatMap((id) => (isBuiltInFlow(id) ? [`${id}: a built-in flow cannot be deleted, only reset`] : [])),
    ...rules.flatMap((rule) => (layer.deleted.includes(rule.flow) || !ids.includes(rule.flow) ? [`the label rule ${JSON.stringify(rule.label)} names ${rule.flow}, which is deleted`] : [])),
    ...layer.deleted.flatMap((id) => {
      const rule = isBuiltInFlow(id) ? undefined : rules.find((each) => each.flow === id);
      return rule === undefined ? [] : [`${id} cannot be deleted: the label rule ${JSON.stringify(rule.label)} names it`];
    }),
    ...textLimits(layer),
    ...cherryPickPatterns(layer),
    ...flowIds(layers).flatMap((id) => {
      const flow = resolveFlow(id, layers);
      // The engine refuses a fixed "who decides" only where this doc sets it (`touched`), so an older value stays readable.
      return flow === null ? [] : flowRefusals(flow, (step) => (step === "rate" ? layer.shared?.decides : layer.flows[id]?.steps[step]?.decides) != null);
    }),
  ];
  return [...new Set(reasons)].toSorted();
}

/** Why a `flows` or `myDefaults` doc is refused (`flow::refusal`), every reason one per line; null for one it takes. */
export function flowsRefusal(inbox: Iterable<InboxEntry>, doc: InboxDoc): string | null {
  const reasons = doc.kind === "flows" ? layerRefusals(doc.layer, layersOf(inbox, null)) : doc.kind === "myDefaults" && doc.flows !== undefined ? layerRefusals(doc.flows, []) : [];
  return reasons.length === 0 ? null : reasons.join("\n");
}

/** The engine's words for a remote doc that changes what runs. */
export const COMMANDS_AT_THE_DESKTOP = "changing the commands Jarvis runs is done at the desktop";

/** What runs in `flows` (the engine's `what_runs`): each step's prompt, Your instructions and step 9's review settings. */
function whatRuns(flows: readonly ResolvedFlow[]): string {
  return JSON.stringify(
    flows.map((flow) => [
      flow.id,
      flow.steps.map(({ key, settings }) => [key, settings.prompt, settings.instructions, settings.reviewerPrompt ?? null, settings.options.kind === "review" ? settings.options : null]),
      // An own step's id, type and what it runs (the engine's `what_runs`): its switch and choices are not what runs.
      flow.own.map((own) => [own.id, own.kind]),
    ]),
  );
}

type Rater = Extract<StepOptions, { kind: "rate" }>;

/** The rater of step 2 `layers` give. */
function raterOf(layers: readonly SourcedLayer[]): Rater | null {
  const options = resolveFlow("feature", layers)?.steps.find((step) => step.key === "rate")?.settings.options;
  return options?.kind === "rate" ? options : null;
}

/** Whether `then` raises the rater over `now` (the engine's `raises`). */
function raises(now: Rater | null, then: Rater | null): boolean {
  if (now === null || then === null) {
    return false;
  }
  const access = ["facts", "github", "full"];
  return then.model.class > now.model.class || access.indexOf(then.access) > access.indexOf(now.access) || (then.trusted && !now.trusted);
}

/** D17: why a remote device's `flows` or `myDefaults` doc is refused (`changes_what_runs`); null for one that changes only switches and choices. */
export function remoteFlowsRefusal(inbox: Iterable<InboxEntry>, doc: InboxDoc): string | null {
  const entries = [...inbox];
  if (doc.kind === "flows") {
    const now = layersOf(entries, doc.repo);
    const then: SourcedLayer[] = [...layersOf(entries, null), { source: "setHere", layer: doc.layer }];
    return whatRuns(resolveAll(now)) !== whatRuns(resolveAll(then)) || raises(raterOf(now), raterOf(then)) ? COMMANDS_AT_THE_DESKTOP : null;
  }
  if (doc.kind === "myDefaults") {
    const old = newestMyDefaultsDoc(entries);
    const now: SourcedLayer[] = old?.flows === undefined ? [] : [{ source: "myDefault", layer: old.flows }];
    const then: SourcedLayer[] = doc.flows === undefined ? [] : [{ source: "myDefault", layer: doc.flows }];
    const ceilingUp = doc.workerCeiling !== undefined && doc.workerCeiling > (old?.workerCeiling ?? REPO_DEFAULTS.workerCeiling);
    const changed =
      whatRuns(resolveAll(now)) !== whatRuns(resolveAll(then)) ||
      raises(raterOf(now), raterOf(then)) ||
      doc.permissionMode !== old?.permissionMode ||
      JSON.stringify(doc.allowList) !== JSON.stringify(old?.allowList) ||
      ceilingUp;
    return changed ? COMMANDS_AT_THE_DESKTOP : null;
  }
  return null;
}

/** What the preview reads of one issue (the engine's `StepFacts`): its labels, the Item's rating, the dev server. */
/**
 * What the preview reads of the issue and its Item: its labels, its rating, whether the repository runs a dev server, and,
 * when the issue is an Item, whether it is in a batch and held for the user's Yes (the start's card, Ruling R46 on step 3).
 */
export type PreviewFacts = { labels: readonly string[]; rating: Rating | null; devServer: boolean; item?: { batch: boolean; heldForYes: boolean } | null };

/** The engine's sizes in their order (`Size`'s `Ord`). */
const SIZES = ["one", "few", "many", "repos"];

/** A Run when rule in words (the engine's `rule_words`). */
function ruleWords(rule: RunWhen): string {
  switch (rule.kind) {
    case "always":
      return "always";
    case "ratingAsks":
      return "the rating asks for a plan";
    case "label":
      return `the Item has the label ${rule.label}`;
    case "sizeAtLeast":
      return `the size is at least ${rule.size}`;
    case "paths":
      return `the change touches ${rule.paths.join(", ")}`;
    case "part":
      return `the change touches the part ${rule.part}`;
  }
}

/** Run when's verdict (the engine's `run_when_verdict`): none when it holds; the fake reads no change, so a paths rule depends on it. */
function runWhenVerdict(rule: RunWhen, facts: PreviewFacts): Verdict | null {
  let holds: boolean | null;
  switch (rule.kind) {
    case "always":
      return null;
    case "ratingAsks":
      holds = facts.rating === null ? null : facts.rating.plan === "needed";
      break;
    case "label":
      holds = facts.labels.some((label) => label.trim().toLowerCase() === rule.label.trim().toLowerCase());
      break;
    case "sizeAtLeast":
      holds = facts.rating === null ? null : facts.rating.signals !== undefined && SIZES.indexOf(facts.rating.signals.size) >= SIZES.indexOf(rule.size);
      break;
    case "paths":
    case "part":
      holds = null;
      break;
  }
  if (holds === true) {
    return null;
  }
  const words = ruleWords(rule);
  if (holds === false) {
    return { kind: "skipped", why: `runs when ${words}` };
  }
  return { kind: "dependsOn", why: `${rule.kind === "paths" || rule.kind === "part" ? "the change" : "the rating"}: runs when ${words}` };
}

/** What an automatic step's Ask me card asks (the engine's `CONFIRM_FIRST`). */
const CONFIRM_FIRST = "confirm before it runs";

/** What the user does at a step that asks (the engine's `decided`). */
const ASKS: Partial<Record<BuiltInStep, string>> = {
  start: "you start it",
  plan: "approve the plan",
  qa: "test it by hand",
  merge: "your Yes",
  report: "read the report",
  questions: "answer the questions",
  approaches: "pick an approach",
  shortDesign: "approve the design",
};

/** Today's reasons a step does not run (the engine's `todays_reason`; the fake has no request Items here). */
function todaysReason(step: BuiltInStep, settings: StepSettings, facts: PreviewFacts): Verdict | null {
  const { options } = settings;
  // A loose Item under "Start after rating" starts once rated, with no start card (the engine's `todays_reason`).
  if (step === "start" && facts.item !== undefined && facts.item !== null && !facts.item.batch && !facts.item.heldForYes) {
    return { kind: "runs" };
  }
  if (step === "issue" && options.kind === "issue" && options.creation === "noIssue") {
    return { kind: "skipped", why: "no issue" };
  }
  if (step === "design") {
    if (facts.rating === null) {
      return { kind: "dependsOn", why: "the rating: runs when the rating says a design is needed" };
    }
    return facts.rating.design === "needed" ? null : { kind: "skipped", why: "the rating says no design is needed" };
  }
  if (step === "review" && options.kind === "review" && options.reviewers.every((reviewer) => reviewer.kind === "prBot")) {
    return { kind: "skipped", why: "no reviewer set" };
  }
  return step === "qa" && !facts.devServer ? { kind: "skipped", why: "no dev server" } : null;
}

/**
 * `flow.preview`'s answer for `flow` on the issue `title` (the engine's `flow::preview`, D22): each step's verdict in
 * order (the switch, a needed step skipped, Run when, today's reasons, who decides) and the names of the steps that
 * ask the user. It rates and runs nothing.
 */
export function previewOf(flow: ResolvedFlow, title: string, facts: PreviewFacts): FlowPreview {
  const verdicts: { key: string; verdict: Verdict }[] = [];
  const skipped = (key: BuiltInStep) => verdicts.find((each) => each.key === key)?.verdict.kind === "skipped";
  for (const { key, settings } of flow.steps) {
    let verdict: Verdict;
    if (isBuiltInKey(key)) {
      const fixed = isRequired(flow.kind, key) || key === "start";
      const needed = (NEEDS[key] ?? []).find(skipped);
      const decides = fixedDecides(flow.kind, key) ?? settings.decides;
      verdict =
        !settings.on && !fixed
          ? { kind: "skipped", why: "switched off" }
          : needed !== undefined
            ? { kind: "skipped", why: `needs step ${STEPS[needed].number} ${STEPS[needed].name}, which is skipped` }
            : ((fixed ? null : runWhenVerdict(settings.runWhen, facts)) ?? todaysReason(key, settings, facts) ?? (decides === "automatic" ? { kind: "runs" } : { kind: "asksYou", why: ASKS[key] ?? CONFIRM_FIRST }));
    } else {
      verdict = !settings.on
        ? { kind: "skipped", why: "switched off" }
        : (runWhenVerdict(settings.runWhen, facts) ?? (settings.decides === "automatic" ? { kind: "runs" } : { kind: "asksYou", why: CONFIRM_FIRST }));
    }
    verdicts.push({ key, verdict });
  }
  const nameOf = (key: string) => (isBuiltInKey(key) ? STEPS[key].name : (flow.own.find((own) => own.id === key)?.name ?? ""));
  return {
    title,
    rows: flow.steps.map(({ key, number }, index) => ({ key, number, name: nameOf(key), verdict: verdicts[index]!.verdict })),
    needsYou: verdicts.filter(({ verdict }) => verdict.kind === "asksYou").map(({ key }) => nameOf(key)),
  };
}

/** `repo`'s flow `flow` as it applies now (My defaults, then its own layer); null for a flow it does not have. */
export function appliedFlow(inbox: Iterable<InboxEntry>, repo: string, flow: string): ResolvedFlow | null {
  return resolveFlow(flow, layersOf(inbox, repo));
}

/**
 * `flows.export`'s text: `repo`'s own layer (its newest taken `flows` doc) as a flow file, every flow and the label
 * rules, or only the flow `flow` when one is named; never step 2 or what the layer deletes.
 */
export function exportOf(inbox: Iterable<InboxEntry>, repo: string, flow: string | null): string {
  const content = fileOfLayer(newestFlowsDoc(inbox, repo)?.layer ?? emptyLayer());
  if (flow === null) {
    return writeFlowFile(content);
  }
  const patch = content.flows[flow];
  return writeFlowFile({ flows: patch === undefined ? {} : { [flow]: patch }, labelRules: null });
}
