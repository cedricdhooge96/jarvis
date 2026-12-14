/**
 * The flow layers (user-flow P4, D1, D2; the engine's `domain::flow` restated): the six built-in flows of
 * `fixtures/flows.json`, then My defaults' layer (the newest taken `myDefaults` doc), then a repository's (its newest
 * taken `flows` doc), each value from the highest layer that sets it. A newest doc is a whole layer, never a patch on the
 * one before: the HUD writes the whole layer back (`model/settings/flows.ts`). The snapshot's form of a flow
 * (`FlowView`) carries no prompt text, only where one is set. A code flow's own steps sit in its `steps` after their
 * point's step, numbered from their place (`7a`, `7b`: D13, D14, the engine's `ordered`); `ownAllowed` is D13's table.
 * Settings reads each value's layer under SET HERE from the snapshot (`StepView.below`, Ruling R41), never from these
 * rules; the fixture transport shows the engine's own views (`transport/fixtureViews.ts`), so it resolves nothing here. The fixed values (Rulings R7, R8) are the engine's tables: `fixedDecides` (who decides)
 * and `takesIfFails` (which steps have a failure path). Pure: no React, no transport.
 */
import flowsJson from "../../../fixtures/flows.json";
import type { BuiltInStep } from "../protocol/generated/BuiltInStep";
import type { Decides } from "../protocol/generated/Decides";
import type { Flow } from "../protocol/generated/Flow";
import type { FlowId } from "../protocol/generated/FlowId";
import type { FlowKind } from "../protocol/generated/FlowKind";
import type { FlowLayer } from "../protocol/generated/FlowLayer";
import type { FlowPatch } from "../protocol/generated/FlowPatch";
import type { FlowSource } from "../protocol/generated/FlowSource";
import type { FlowView } from "../protocol/generated/FlowView";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { OwnPoint } from "../protocol/generated/OwnPoint";
import type { OwnStep } from "../protocol/generated/OwnStep";
import type { OwnStepKind } from "../protocol/generated/OwnStepKind";
import type { RunWhen } from "../protocol/generated/RunWhen";
import type { StepKey } from "../protocol/generated/StepKey";
import type { StepPatch } from "../protocol/generated/StepPatch";
import type { StepSettings } from "../protocol/generated/StepSettings";
import type { StepSources } from "../protocol/generated/StepSources";
import { byTaking } from "./question";
import { STEPS } from "./strip";

/** The six built-in flows, as `fixtures/flows.json` holds them. */
const BUILT_IN = (flowsJson as unknown as { flows: Flow[] }).flows;

/** The built-in flows' ids, in the engine's order (`FlowId::BUILT_IN`). */
export const BUILT_IN_FLOWS: readonly FlowId[] = ["feature", "quick-fix", "quick-task", "research", "brainstorm", "review-request"];

/** Each kind's steps in their order (the engine's `flow::steps`). */
export const KIND_STEPS: Readonly<Record<FlowKind, readonly BuiltInStep[]>> = {
  code: ["issue", "rate", "start", "claim", "design", "plan", "workspace", "implement", "checks", "review", "qa", "publish", "follow", "merge", "afterMerge", "cleanUp"],
  research: ["issue", "rate", "start", "claim", "investigate", "report", "cleanUp"],
  brainstorm: ["start", "questions", "approaches", "shortDesign", "cleanUp"],
  reviewRequest: ["quickRead", "sendReview", "issue", "workspace", "implement", "checks", "publish", "follow", "merge", "cleanUp"],
};

/** The steps a flow of each kind may not switch off (the engine's `flow::required`). */
const REQUIRED: Readonly<Record<FlowKind, readonly BuiltInStep[]>> = {
  code: ["issue", "rate", "workspace", "implement", "publish", "cleanUp"],
  research: ["issue", "rate", "investigate", "report", "cleanUp"],
  brainstorm: ["questions", "shortDesign", "cleanUp"],
  reviewRequest: ["quickRead", "sendReview", "cleanUp"],
};

/** Whether `step` is Required in a flow of `kind`: no switch. */
export function isRequired(kind: FlowKind, step: BuiltInStep): boolean {
  return REQUIRED[kind].includes(step);
}

/**
 * "Who decides" where it is not the user's to change (the engine's `flow::fixed_decides`, Ruling R7): steps 1, 2 and
 * V1 Automatic; steps 3, 4b, 10, R2, B1 to B3 Ask me (their own card is the step). Only for a step the flow's kind has.
 */
const FIXED_DECIDES: Readonly<Partial<Record<BuiltInStep, Decides>>> = {
  issue: "automatic",
  rate: "automatic",
  quickRead: "automatic",
  start: "askMe",
  design: "askMe",
  qa: "askMe",
  report: "askMe",
  questions: "askMe",
  approaches: "askMe",
  shortDesign: "askMe",
};

/** The fixed "who decides" of `step` in a flow of `kind`; null where the user sets it. */
export function fixedDecides(kind: FlowKind, step: BuiltInStep): Decides | null {
  return KIND_STEPS[kind].includes(step) ? (FIXED_DECIDES[step] ?? null) : null;
}

/** The steps with a failure path after their fix rounds and escalation (the engine's `flow::takes_if_fails`, Ruling R8). */
const TAKES_IF_FAILS: readonly BuiltInStep[] = ["implement", "checks", "review", "publish", "follow"];

/**
 * Whether `step` of a flow of `kind` takes If it fails: steps 7, 8, 9, 11 and 12 of a code flow, and those the Review
 * request flow has (no 9); every other step stops.
 */
export function takesIfFails(kind: FlowKind, step: BuiltInStep): boolean {
  return (kind === "code" || kind === "reviewRequest") && KIND_STEPS[kind].includes(step) && TAKES_IF_FAILS.includes(step);
}

/**
 * The Run when a Review request flow's take-over steps keep (the engine's `flow::fixed_run_when`): the engine refuses a
 * layer that changes it, so the builder shows it read only. Null where the user sets it.
 */
export function fixedRunWhen(kind: FlowKind, step: BuiltInStep): RunWhen | null {
  if (kind !== "reviewRequest") {
    return null;
  }
  switch (step) {
    case "issue":
    case "workspace":
    case "implement":
    case "checks":
    case "publish":
      return { kind: "takenOver" };
    case "follow":
    case "merge":
      return { kind: "approvedOrTakenOver" };
    default:
      return null;
  }
}

/**
 * The Review request flow's steps that write what others see (the engine's `flow::REVIEW_WRITES`): a review, a push, a
 * fix round's push on a taken-over PR, a merge. The engine takes Automatic on them only from the desktop and only in a
 * repository's own layer (anti-goal 4: My defaults sets every repository at once, and a paired device is refused
 * whatever the desktop's switch says).
 */
const REVIEW_WRITES: readonly BuiltInStep[] = ["sendReview", "publish", "follow", "merge"];

/** Whether `step` of a flow of `kind` is one of the Review request flow's writes others see. */
export function reviewWrite(kind: FlowKind, step: BuiltInStep): boolean {
  return kind === "reviewRequest" && REVIEW_WRITES.includes(step);
}

/** The steps each step needs on (the engine's `flow::needs`): 12, 13 need 11; 14 needs 13; 8, 9, 10 need 7. */
export const NEEDS: Readonly<Partial<Record<BuiltInStep, readonly BuiltInStep[]>>> = {
  follow: ["publish"],
  merge: ["publish"],
  afterMerge: ["merge"],
  checks: ["implement"],
  review: ["implement"],
  qa: ["implement"],
};

/** The longest "Your instructions", an own agent step's text and a gate's question: 4 KiB (the engine's `MAX_INSTRUCTIONS`). */
export const MAX_INSTRUCTIONS = 4 * 1024;
/** The longest full prompt: 64 KiB (`MAX_PROMPT`). */
export const MAX_PROMPT = 64 * 1024;

/** Whether `key` names a built-in step (`plan`), not an own step (`o3`). */
export function isBuiltInKey(key: StepKey): key is BuiltInStep {
  return Object.hasOwn(STEPS, key);
}

/** The built-in step each of D13's points follows (the engine's `OwnPoint::anchor`). */
export const OWN_ANCHOR: Readonly<Record<OwnPoint, BuiltInStep>> = {
  afterPlan: "plan",
  afterImplement: "implement",
  beforePr: "qa",
  afterCiGreen: "follow",
  afterMerge: "merge",
};

/** D13's five points, in the flow's order. */
export const OWN_POINT_ORDER: readonly OwnPoint[] = ["afterPlan", "afterImplement", "beforePr", "afterCiGreen", "afterMerge"];

/**
 * Whether an own step of `kind` may run at `point` (D13's table, the engine's `OwnStep::allowed`): a fresh agent and a
 * gate anywhere; a command, a session agent and a review only where a worktree and an open PR's change are there.
 */
export function ownAllowed(point: OwnPoint, kind: OwnStepKind["kind"]): boolean {
  return kind === "freshAgent" || kind === "gate" || point === "afterImplement" || point === "beforePr" || point === "afterCiGreen";
}

/** `a` for the first own step at a point, `b` for the second, … (the engine's `letter`). */
function ownLetter(index: number): string {
  return index < 26 ? String.fromCharCode(97 + index) : "z";
}

/** Each own step's number from its place (D14): its point's step number and its letter among the steps there (`7a`, `7b`). */
export function ownNumbers(own: readonly OwnStep[]): Map<string, string> {
  const numbers = new Map<string, string>();
  for (const point of OWN_POINT_ORDER) {
    own.filter((step) => step.point === point).forEach((step, index) => numbers.set(step.id, `${STEPS[OWN_ANCHOR[point]].number}${ownLetter(index)}`));
  }
  return numbers;
}

/** A text's size as the engine counts it: its UTF-8 bytes. */
export function bytesOf(text: string): number {
  return new TextEncoder().encode(text).length;
}

/** Whether `id` is a built-in flow's. */
export function isBuiltInFlow(id: FlowId): boolean {
  return BUILT_IN_FLOWS.includes(id);
}

/** A layer that sets nothing. */
export function emptyLayer(): FlowLayer {
  return { shared: null, flows: {}, labelRules: null, deleted: [] };
}

/** A step change that sets nothing. */
export function emptyPatch(): StepPatch {
  return { on: null, decides: null, model: null, instructions: null, prompt: null, runWhen: null, ifFails: null, options: null };
}

/** A flow change that sets nothing. */
export function emptyFlowPatch(): FlowPatch {
  return { name: null, kind: null, steps: {}, own: null };
}

const ALL_DEFAULT: StepSources = { on: "default", decides: "default", model: "default", instructions: "default", prompt: "default", runWhen: "default", ifFails: "default", options: "default", reviewerPrompt: "default" };

const allFrom = (source: FlowSource): StepSources => ({ on: source, decides: source, model: source, instructions: source, prompt: source, runWhen: source, ifFails: source, options: source, reviewerPrompt: source });

/** One layer under its source word. */
export type SourcedLayer = { source: FlowSource; layer: FlowLayer };

/** A flow as the layers resolve it: each step's settings (prompts included) and where each value comes from. */
export type ResolvedFlow = {
  id: FlowId;
  name: string;
  kind: FlowKind;
  /** The built-in steps in their order, each code flow's own steps after their point's step (the engine's `ordered`). */
  steps: { key: StepKey; number: string; settings: StepSettings; sources: StepSources }[];
  own: OwnStep[];
  ownSource: FlowSource;
};

/** The built-in flow of `kind` a user flow starts from: Feature for a code flow (the engine's `base_of`). */
function baseOf(kind: FlowKind): Flow | undefined {
  const id = kind === "code" ? "feature" : kind;
  return structuredClone(BUILT_IN.find((flow) => flow.id === id));
}

/** `settings` with each value `patch` sets, from `source` (`StepSettings::apply`). */
function applyPatch(settings: StepSettings, sources: StepSources, patch: StepPatch, source: FlowSource): void {
  for (const field of Object.keys(sources) as (keyof StepSources)[]) {
    const value = patch[field];
    if (value !== null && value !== undefined) {
      (settings as Record<string, unknown>)[field] = structuredClone(value);
      sources[field] = source;
    }
  }
}

/** The flow `id` as `layers` (lowest first) resolve it; null for a flow no layer holds, or one a layer deleted (`flow::resolve`). */
export function resolveFlow(id: FlowId, layers: readonly SourcedLayer[]): ResolvedFlow | null {
  let flow: Flow | undefined = structuredClone(BUILT_IN.find((each) => each.id === id));
  let nameAndKind: { name: string; kind: FlowKind } | null = flow === undefined ? null : { name: flow.name, kind: flow.kind };
  let sources = new Map<BuiltInStep, StepSources>(flow === undefined ? [] : (Object.keys(flow.steps) as BuiltInStep[]).map((step) => [step, { ...ALL_DEFAULT }]));
  let ownSource: FlowSource = "default";
  for (const { source, layer } of layers) {
    if (!isBuiltInFlow(id) && layer.deleted.includes(id)) {
      flow = undefined;
      nameAndKind = null;
      continue;
    }
    const patch = layer.flows[id];
    if (patch !== undefined) {
      if (flow === undefined) {
        if (patch.kind === null) {
          return null;
        }
        const base = baseOf(patch.kind);
        if (base === undefined) {
          return null;
        }
        base.id = id;
        sources = new Map((Object.keys(base.steps) as BuiltInStep[]).map((step) => [step, allFrom(source)]));
        nameAndKind = { name: base.name, kind: patch.kind };
        flow = base;
      }
      if (patch.name !== null && nameAndKind !== null) {
        nameAndKind.name = patch.name;
      }
      for (const [step, stepPatch] of Object.entries(patch.steps) as [BuiltInStep, StepPatch | undefined][]) {
        const settings = flow.steps[step];
        const stepSources = sources.get(step);
        if (settings !== undefined && stepSources !== undefined && stepPatch !== undefined) {
          applyPatch(settings, stepSources, stepPatch, source);
        }
      }
      if (patch.own !== null) {
        flow.own = structuredClone(patch.own);
        ownSource = source;
      }
    }
    const rate = flow?.steps.rate;
    const rateSources = sources.get("rate");
    if (layer.shared !== null && rate !== undefined && rateSources !== undefined) {
      applyPatch(rate, rateSources, layer.shared, source);
    }
  }
  if (flow === undefined || nameAndKind === null) {
    return null;
  }
  const { kind } = nameAndKind;
  const numbers = ownNumbers(flow.own);
  const steps = KIND_STEPS[kind].flatMap((key): ResolvedFlow["steps"] => {
    const settings = flow.steps[key];
    if (settings === undefined) {
      return [];
    }
    const own = kind === "code" ? flow.own.filter((step) => OWN_ANCHOR[step.point] === key) : [];
    return [
      { key, number: STEPS[key].number, settings, sources: sources.get(key) ?? { ...ALL_DEFAULT } },
      ...own.map((step) => ({ key: step.id, number: numbers.get(step.id) ?? "", settings: step.settings, sources: allFrom(ownSource) })),
    ];
  });
  return { id: flow.id, name: nameAndKind.name, kind, steps, own: flow.own, ownSource };
}

/** A step's settings with no prompt text, and where each prompt set comes from (`without_prompts`). */
function withoutPrompts(settings: StepSettings, sources: StepSources): { settings: StepSettings; promptSet: FlowSource | null; reviewerPromptSet: FlowSource | null } {
  const { prompt, reviewerPrompt, ...rest } = settings;
  return { settings: { ...structuredClone(rest), prompt: null }, promptSet: prompt === null ? null : sources.prompt, reviewerPromptSet: (reviewerPrompt ?? null) === null ? null : sources.reviewerPrompt };
}

/**
 * The snapshot's form of a flow (`ResolvedFlow::view`): no prompt text, only whether one is set and where from; each
 * built-in step with its values in `below` (the same flow under the scope's own layer, Ruling R41), and the own steps there.
 */
export function viewOfFlow(flow: ResolvedFlow, below: ResolvedFlow | null = flow): FlowView {
  const steps = flow.steps.map(({ key, number, settings, sources }) => {
    const builtIn = isBuiltInKey(key);
    const under = builtIn ? below?.steps.find((each) => each.key === key) : undefined;
    return {
      key,
      number,
      name: builtIn ? STEPS[key].name : (flow.own.find((own) => own.id === key)?.name ?? ""),
      ...withoutPrompts(settings, sources),
      sources: { ...sources },
      required: builtIn && isRequired(flow.kind, key),
      fixedDecides: builtIn && fixedDecides(flow.kind, key) !== null,
      below: under === undefined ? null : { ...withoutPrompts(under.settings, under.sources), sources: { ...under.sources } },
    };
  });
  return {
    id: flow.id,
    name: flow.name,
    kind: flow.kind,
    builtIn: isBuiltInFlow(flow.id),
    steps,
    own: structuredClone(flow.own),
    ownSource: flow.ownSource,
    ownBelow: { value: structuredClone(below?.own ?? []), source: below?.ownSource ?? "default" },
  };
}

type Of<K extends InboxDoc["kind"]> = Extract<InboxEntry, { kind: K }>;

/** The newest taken doc of `inbox` that `pick` keeps (`byTaking`: the one the engine took last). */
function newestTaken<D extends InboxEntry>(inbox: Iterable<InboxEntry>, pick: (entry: InboxEntry) => entry is D): D | null {
  let newest: D | null = null;
  for (const entry of inbox) {
    if (entry.doneAt !== null && pick(entry) && (newest === null || byTaking(entry, newest) > 0)) {
      newest = entry;
    }
  }
  return newest;
}

/** The newest taken `myDefaults` doc: My defaults' whole layer; null with none. */
export function newestMyDefaultsDoc(inbox: Iterable<InboxEntry>): Of<"myDefaults"> | null {
  return newestTaken(inbox, (entry): entry is Of<"myDefaults"> => entry.kind === "myDefaults");
}

/** `repo`'s newest taken `flows` doc: its whole layer; null with none. */
export function newestFlowsDoc(inbox: Iterable<InboxEntry>, repo: string): Of<"flows"> | null {
  const wanted = repo.toLowerCase();
  return newestTaken(inbox, (entry): entry is Of<"flows"> => entry.kind === "flows" && entry.repo.toLowerCase() === wanted);
}

/** The layers over the built-in flows, lowest first: My defaults', then `repo`'s own when one is named (`layers_of`). */
export function layersOf(inbox: Iterable<InboxEntry>, repo: string | null): SourcedLayer[] {
  const entries = [...inbox];
  const mine = newestMyDefaultsDoc(entries)?.flows;
  const here = repo === null ? undefined : newestFlowsDoc(entries, repo)?.layer;
  return [...(mine === undefined ? [] : [{ source: "myDefault" as const, layer: mine }]), ...(here === undefined ? [] : [{ source: "setHere" as const, layer: here }])];
}

/** `layer` with no prompt text: each step's full prompt and step 5's plan reviewer's (its own key, R29) left out (`scrub_prompts`). */
export function scrubPrompts(layer: FlowLayer): FlowLayer {
  const scrub = (patch: StepPatch): StepPatch => {
    const scrubbed = { ...patch, prompt: null };
    delete scrubbed.reviewerPrompt;
    return scrubbed;
  };
  return {
    ...layer,
    shared: layer.shared === null ? null : scrub(layer.shared),
    flows: Object.fromEntries(
      Object.entries(layer.flows).map(([id, patch]) => [
        id,
        { ...patch, steps: Object.fromEntries(Object.entries(patch.steps).map(([step, each]) => [step, each === undefined ? each : scrub(each)])) },
      ]),
    ),
  };
}
