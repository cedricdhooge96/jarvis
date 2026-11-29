/**
 * The fake engine's flow file (user-flow P4 Tasks 11 and 15; the engine's `domain::flow_file` and `flow_history`
 * restated for the fixture transport only, Ruling R9): Export's text, History's versions, Compare with default, and the
 * answers of `flows.import` and `flows.restore`, in the engine's keys and words. The HUD itself never parses or
 * compares a flow file: it words what the engine answers (`model/flowFile.ts`). The read here is the fake's own short
 * one (one JSON object, the version, no permission, allow list or step 2, each refusal at its key's line); the engine's
 * is the one that decides what runs. Pure: no transport.
 */
import type { FlowChange } from "../protocol/generated/FlowChange";
import type { FlowId } from "../protocol/generated/FlowId";
import type { FlowKind } from "../protocol/generated/FlowKind";
import type { FlowLayer } from "../protocol/generated/FlowLayer";
import type { FlowPatch } from "../protocol/generated/FlowPatch";
import type { FlowsChange } from "../protocol/generated/FlowsChange";
import type { FlowsImport } from "../protocol/generated/FlowsImport";
import type { FlowVersion } from "../protocol/generated/FlowVersion";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { LabelRule } from "../protocol/generated/LabelRule";
import type { ModelChoice } from "../protocol/generated/ModelChoice";
import type { OwnPoint } from "../protocol/generated/OwnPoint";
import type { OwnStep } from "../protocol/generated/OwnStep";
import type { OwnStepKind } from "../protocol/generated/OwnStepKind";
import type { ReviewSetup } from "../protocol/generated/ReviewSetup";
import type { RunWhen } from "../protocol/generated/RunWhen";
import type { StepKey } from "../protocol/generated/StepKey";
import type { StepPatch } from "../protocol/generated/StepPatch";
import type { StepSettings } from "../protocol/generated/StepSettings";
import { BUILT_IN_FLOWS, emptyLayer, isBuiltInFlow, isBuiltInKey, labelRulesOf, layersOf, newestFlowsDoc, resolveFlow, type ResolvedFlow, type SourcedLayer } from "../model/flowLayers";
import { flowsRefusal } from "./flowRules";
import { byTaking } from "../model/question";
import { STEPS } from "../model/strip";

/** The format's version, the file's `jarvis` value. */
export const FILE_VERSION = 1;

/** What a flow file holds: the flows it sets and its label rules (none: it sets none). Never step 2. */
export type FileContent = { flows: Record<FlowId, FlowPatch>; labelRules: LabelRule[] | null };

// ---------------------------------------------------------------------------------------------------------------------
// The differences (the engine's `layer_changes`, `flow_differences` and `new_commands`).

/** A word of a command, quoted when it holds a space, a quote or a control character, or is empty (the engine's `quoted`). */
function quoted(word: string): string {
  // eslint-disable-next-line no-control-regex -- a control character is what the rule looks for
  return word === "" || /[\s"\u0000-\u001f\u007f]/.test(word) ? JSON.stringify(word) : word;
}

/** A command's words as the card shows them. */
function shown(argv: readonly string[]): string {
  return argv.map(quoted).join(" ");
}

/** A command's program and arguments (a `Command` is its words joined by one space on the wire). */
function wordsOf(command: string): string[] {
  return command.trim().split(/\s+/).filter((word) => word !== "");
}

/** An option's value in words (the engine's `json_words`): none for null, on or off, the number or text, a list's items joined. */
function jsonWords(value: unknown): string | null {
  return wordsJoined(value, ", ");
}

function wordsJoined(value: unknown, list: string): string | null {
  if (value === null || value === undefined) {
    return null;
  }
  if (typeof value === "boolean") {
    return value ? "on" : "off";
  }
  if (typeof value === "number" || typeof value === "string") {
    return String(value);
  }
  if (Array.isArray(value)) {
    if (value.length === 0) {
      return "none";
    }
    return value
      .flatMap((item) => {
        const words = typeof item === "string" && list === " " ? quoted(item) : wordsJoined(item, " ");
        return words === null ? [] : [words];
      })
      .join(list);
  }
  const fields = value as Record<string, unknown>;
  const rest = Object.keys(fields)
    .filter((name) => name !== "kind")
    .toSorted()
    .map((name) => fields[name]);
  return ["kind" in fields ? fields["kind"] : undefined, ...rest]
    .flatMap((each) => {
      const words = each === undefined ? null : wordsJoined(each, " ");
      return words === null ? [] : [words];
    })
    .join(" ");
}

const onWord = (on: boolean) => (on ? "on" : "off");
const decidesWord = (decides: StepSettings["decides"]) => (decides === "automatic" ? "Auto" : "You");
const IF_FAILS_WORDS: Readonly<Record<StepSettings["ifFails"], string>> = { stop: "stop", retry: "retry", askMe: "ask me", skip: "skip" };
const POINT_WORDS: Readonly<Record<OwnPoint, string>> = { afterPlan: "after Plan", afterImplement: "after Implement", beforePr: "before the PR", afterCiGreen: "after CI is green", afterMerge: "after the merge" };
const OWN_KIND_WORDS: Readonly<Record<OwnStepKind["kind"], string>> = { command: "Command", sessionAgent: "Agent step", freshAgent: "Fresh agent step", review: "Review", gate: "Gate" };
const KIND_WORDS: Readonly<Record<FlowKind, string>> = { code: "code", research: "research", brainstorm: "brainstorm" };

function modelWords(model: ModelChoice): string {
  return model.kind === "fromRating" ? "from the rating" : model.step;
}

function runWhenWords(run: RunWhen): string {
  switch (run.kind) {
    case "always":
      return "always";
    case "ratingAsks":
      return "the rating asks";
    case "label":
      return `label ${run.label}`;
    case "paths":
      return `paths ${run.paths.join(", ")}`;
    case "sizeAtLeast":
      return `size at least ${run.size}`;
    case "part":
      return `part ${run.part}`;
  }
}

/** An own step as board 3.8 words it: `Command · pnpm audit --prod after Implement`. */
function ownWords(own: OwnStep): string {
  const what = own.kind.kind === "command" ? own.kind.command : own.name;
  return `${OWN_KIND_WORDS[own.kind.kind]} · ${what} ${POINT_WORDS[own.point]}`;
}

/** A text that never travels (a full prompt, the plan reviewer's): `set`, and `changed` when both sides set another. */
function textSet(from: string | null | undefined, to: string | null | undefined): [string | null, string | null] {
  const [was, is] = [from ?? null, to ?? null];
  if (was !== null && is !== null && was !== is) {
    return ["set", "changed"];
  }
  return [was === null ? null : "set", is === null ? null : "set"];
}

/** One flow as the diff reads it: its steps in order with their settings, and its own steps. */
type FlowShape = { id: FlowId; steps: { key: StepKey; settings: StepSettings }[]; own: readonly OwnStep[] };

const shapeOf = (flow: ResolvedFlow): FlowShape => ({ id: flow.id, steps: flow.steps.map(({ key, settings }) => ({ key, settings })), own: flow.own });

const settingsAt = (shape: FlowShape, key: StepKey) => shape.steps.find((step) => step.key === key)?.settings;
const ownAt = (shape: FlowShape, key: StepKey) => (isBuiltInKey(key) ? undefined : shape.own.find((own) => own.id === key));
const stepName = (shape: FlowShape, key: StepKey) => (isBuiltInKey(key) ? STEPS[key].name : (ownAt(shape, key)?.name ?? key));

/** Each command reviewer's program and arguments. */
function reviewerCommands(setup: Pick<ReviewSetup, "reviewers">): string[][] {
  return setup.reviewers.flatMap((reviewer) => (reviewer.kind === "command" ? [reviewer.argv] : []));
}

/** The commands a flow runs, each its argument list as JSON (so two compare as lists). */
function commandsOf(shape: FlowShape): Set<string> {
  const commands = new Set<string>();
  for (const { key, settings } of shape.steps) {
    if (settings.options.kind === "review") {
      reviewerCommands(settings.options).forEach((argv) => commands.add(JSON.stringify(argv)));
    }
    const own = ownAt(shape, key);
    if (own?.kind.kind === "command") {
      commands.add(JSON.stringify(wordsOf(own.kind.command)));
    } else if (own?.kind.kind === "review") {
      reviewerCommands(own.kind.review).forEach((argv) => commands.add(JSON.stringify(argv)));
    }
  }
  return commands;
}

/** The order of the keys of `old` and `next`: `next`'s, each key only `old` holds after the key it followed there. */
function mergedKeys(old: FlowShape, next: FlowShape): StepKey[] {
  const keys = next.steps.map((step) => step.key);
  old.steps.forEach(({ key }, index) => {
    if (keys.includes(key)) {
      return;
    }
    const before = index > 0 ? keys.indexOf(old.steps[index - 1]!.key) : -1;
    keys.splice(before < 0 ? 0 : before + 1, 0, key);
  });
  return keys;
}

/** The changes found so far: one is kept only where its two sides differ. */
class Changes {
  readonly list: FlowChange[] = [];
  push(key: string, step: StepKey | null, from: string | null, to: string | null): void {
    if (from !== to) {
      this.list.push({ key, step, from, to });
    }
  }
}

const stepPrefix = (id: FlowId, key: StepKey) => (key === "rate" ? `shared.${key}` : `${id}.${key}`);

function ownChanges(changes: Changes, prefix: string, key: StepKey, was: OwnStep, is: OwnStep): void {
  changes.push(`${prefix}.point`, key, POINT_WORDS[was.point], POINT_WORDS[is.point]);
  changes.push(`${prefix}.name`, key, was.name, is.name);
  const [a, b] = [was.kind, is.kind];
  let what: string;
  let from: string;
  let to: string;
  if (a.kind === "command" && b.kind === "command") {
    [what, from, to] = ["command", a.command, b.command];
  } else if ((a.kind === "sessionAgent" || a.kind === "freshAgent") && a.kind === b.kind) {
    [what, from, to] = ["text", a.text, (b as { text: string }).text];
  } else if (a.kind === "gate" && b.kind === "gate") {
    [what, from, to] = ["question", a.question, b.question];
  } else if (a.kind === "review" && b.kind === "review") {
    [what, from, to] = ["review", jsonWords(a.review) ?? "", jsonWords(b.review) ?? ""];
  } else {
    [what, from, to] = ["kind", OWN_KIND_WORDS[a.kind], OWN_KIND_WORDS[b.kind]];
  }
  changes.push(`${prefix}.${what}`, key, from, to);
}

function settingsChanges(changes: Changes, prefix: string, key: StepKey, was: StepSettings, is: StepSettings): void {
  const value = (name: string, from: string | null, to: string | null) => changes.push(`${prefix}.${name}`, key, from, to);
  value("on", onWord(was.on), onWord(is.on));
  value("decides", decidesWord(was.decides), decidesWord(is.decides));
  value("model", was.model === null ? null : modelWords(was.model), is.model === null ? null : modelWords(is.model));
  value("instructions", was.instructions, is.instructions);
  value("prompt", ...textSet(was.prompt, is.prompt));
  value("reviewerPrompt", ...textSet(was.reviewerPrompt ?? null, is.reviewerPrompt ?? null));
  value("runWhen", runWhenWords(was.runWhen), runWhenWords(is.runWhen));
  value("ifFails", IF_FAILS_WORDS[was.ifFails], IF_FAILS_WORDS[is.ifFails]);
  if (was.options.kind !== is.options.kind) {
    value("options", was.options.kind, is.options.kind);
    return;
  }
  const [a, b] = [was.options as Record<string, unknown>, is.options as Record<string, unknown>];
  const names = [...new Set([...Object.keys(a), ...Object.keys(b)])].filter((name) => name !== "kind").toSorted();
  for (const name of names) {
    value(`options.${name}`, jsonWords(a[name]), jsonWords(b[name]));
  }
}

function flowChanges(changes: Changes, old: FlowShape, next: FlowShape): void {
  for (const key of mergedKeys(old, next)) {
    const prefix = stepPrefix(next.id, key);
    const [was, is] = [ownAt(old, key), ownAt(next, key)];
    if (was === undefined && is !== undefined) {
      changes.push(`${next.id}.own`, key, null, ownWords(is));
      continue;
    }
    if (was !== undefined && is === undefined) {
      changes.push(`${next.id}.own`, key, ownWords(was), null);
      continue;
    }
    if (was !== undefined && is !== undefined) {
      ownChanges(changes, prefix, key, was, is);
    }
    const [from, to] = [settingsAt(old, key), settingsAt(next, key)];
    if (from !== undefined && to !== undefined) {
      settingsChanges(changes, prefix, key, from, to);
    }
  }
}

/** One layer alone, as a stack over the built-in flows. */
const alone = (layer: FlowLayer): SourcedLayer[] => [{ source: "setHere", layer }];

/** The built-in flows' ids, then each user flow any layer of either stack holds, in id order (the engine's `flow_ids`). */
function flowIdsOf(from: readonly SourcedLayer[], to: readonly SourcedLayer[]): FlowId[] {
  const users = [...new Set([...from, ...to].flatMap(({ layer }) => Object.keys(layer.flows)))].filter((id) => !isBuiltInFlow(id)).toSorted();
  return [...BUILT_IN_FLOWS, ...users];
}

/** Each change once, in its order. */
function onceEach(changes: readonly FlowChange[]): FlowChange[] {
  const seen = new Set<string>();
  return changes.filter((change) => {
    const key = JSON.stringify([change.key, change.step, change.from, change.to]);
    return !seen.has(key) && seen.add(key) !== undefined;
  });
}

/** The label rules' changes: `labelRules.<label>`, from and to its flow (a label's first rule, the stack's rules). */
function labelRuleChanges(changes: Changes, from: readonly SourcedLayer[], to: readonly SourcedLayer[]): void {
  const rules = (layers: readonly SourcedLayer[]) => {
    const flows = new Map<string, FlowId>();
    for (const rule of labelRulesOf(layers).value) {
      if (!flows.has(rule.label)) {
        flows.set(rule.label, rule.flow);
      }
    }
    return flows;
  };
  const [old, next] = [rules(from), rules(to)];
  for (const label of new Set([...next.keys(), ...old.keys()])) {
    changes.push(`labelRules.${label}`, null, old.get(label) ?? null, next.get(label) ?? null);
  }
}

/** The differences from the layer `from` to the layer `to`, each flow resolved over the built-in flows (`layer_changes`). */
export function layerChanges(from: FlowLayer, to: FlowLayer): FlowChange[] {
  return stackChanges(alone(from), alone(to));
}

/** The differences from the layers `from` to the layers `to`, each lowest first over the built-in flows (`stack_changes`). */
export function stackChanges(from: readonly SourcedLayer[], to: readonly SourcedLayer[]): FlowChange[] {
  const changes = new Changes();
  for (const id of flowIdsOf(from, to)) {
    const [old, next] = [resolveFlow(id, from), resolveFlow(id, to)];
    if (old !== null && next !== null) {
      changes.push(`${id}.name`, null, old.name, next.name);
      if (old.kind === next.kind) {
        flowChanges(changes, shapeOf(old), shapeOf(next));
      } else {
        changes.push(`${id}.kind`, null, KIND_WORDS[old.kind], KIND_WORDS[next.kind]);
      }
    } else {
      changes.push(id, null, old?.name ?? null, next?.name ?? null);
    }
  }
  labelRuleChanges(changes, from, to);
  return onceEach(changes.list);
}

/**
 * Each value of `flow` that differs from `base`, in `flow`'s step order, keyed by `flow`'s id (the engine's
 * `flow_differences`: Compare with default reads a flow against its built-in flow).
 */
export function flowDifferences(base: ResolvedFlow, flow: ResolvedFlow): FlowChange[] {
  const changes = new Changes();
  flowChanges(changes, { ...shapeOf(base), id: flow.id }, shapeOf(flow));
  return changes.list;
}

/** Step 5's plan reviewer prompt, the Review step's focus, an own agent step's text. */
const planReviewer = (settings: StepSettings | undefined) => settings?.reviewerPrompt ?? null;
const reviewFocus = (settings: StepSettings | undefined) => (settings?.options.kind === "review" ? settings.options.focus : null);
const agentText = (kind: OwnStepKind | undefined) => (kind?.kind === "sessionAgent" || kind?.kind === "freshAgent" ? kind.text : null);

/** What `next` runs that `old` (the same flow before; none: a new flow) did not: each new command, each changed text. */
function textsAndCommands(old: FlowShape | null, next: FlowShape): string[] {
  const ran = old === null ? new Set<string>() : commandsOf(old);
  const named: string[] = [];
  const command = (argv: readonly string[]) => {
    if (!ran.has(JSON.stringify(argv))) {
      named.push(shown(argv));
    }
  };
  for (const { key, settings: is } of next.steps) {
    const was = old === null ? undefined : settingsAt(old, key);
    const name = stepName(next, key);
    if ((was?.prompt ?? null) !== (is.prompt ?? null)) {
      named.push(`prompt of ${name}`);
    }
    if ((was?.instructions ?? null) !== (is.instructions ?? null)) {
      named.push(`${name}: instructions`);
    }
    if ((planReviewer(was) ?? null) !== (planReviewer(is) ?? null)) {
      named.push("prompt of the plan reviewer");
    }
    if (is.options.kind === "review") {
      if ((reviewFocus(was) ?? null) !== (is.options.focus ?? null)) {
        named.push(`${name}: focus`);
      }
      reviewerCommands(is.options).forEach(command);
    }
    const own = ownAt(next, key);
    if (own === undefined) {
      continue;
    }
    const before = old === null ? undefined : ownAt(old, key);
    switch (own.kind.kind) {
      case "command":
        command(wordsOf(own.kind.command));
        break;
      case "review":
        reviewerCommands(own.kind.review).forEach(command);
        break;
      case "sessionAgent":
      case "freshAgent":
        if (agentText(before?.kind) !== own.kind.text) {
          named.push(`prompt of ${name}`);
        }
        break;
      case "gate":
        if ((before?.kind.kind === "gate" ? before.kind.question : null) !== own.kind.question) {
          named.push(`${name}: question`);
        }
        break;
    }
  }
  return named;
}

/**
 * The commands `to` runs that `from` did not, and the texts that changed (the engine's `new_commands`), once each:
 * named on the flow file's card and in Import before the user's Yes (spec §9.5, Review Focus 3).
 */
export function newCommands(from: FlowLayer, to: FlowLayer): string[] {
  return stackNewCommands(alone(from), alone(to));
}

/** `newCommands` over two stacks of layers (the engine's `stack_new_commands`). */
export function stackNewCommands(from: readonly SourcedLayer[], to: readonly SourcedLayer[]): string[] {
  const named = flowIdsOf(from, to).flatMap((id) => {
    const next = resolveFlow(id, to);
    if (next === null) {
      return [];
    }
    const old = resolveFlow(id, from);
    return textsAndCommands(old === null ? null : shapeOf(old), shapeOf(next));
  });
  return [...new Set(named)];
}

// ---------------------------------------------------------------------------------------------------------------------
// Export, History and Compare.

/** `value` with every object's keys in sorted order (the engine's `serde_json::Value`, which keeps no order). */
function sortedKeys(value: unknown): unknown {
  if (Array.isArray(value)) {
    return value.map(sortedKeys);
  }
  if (typeof value === "object" && value !== null) {
    return Object.fromEntries(
      Object.keys(value)
        .toSorted()
        .map((key) => [key, sortedKeys((value as Record<string, unknown>)[key])]),
    );
  }
  return value;
}

/** A flow patch's JSON without what it does not set: a null name, kind or own list, no steps, each step's null values. */
function leaveOutUnset(patch: FlowPatch): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const [field, value] of Object.entries(patch)) {
    if (value === null || value === undefined) {
      continue;
    }
    if (field === "steps") {
      const steps = Object.fromEntries(
        Object.entries(value as Record<string, Record<string, unknown>>).map(([step, each]) => [step, Object.fromEntries(Object.entries(each).filter(([, set]) => set !== null && set !== undefined))]),
      );
      if (Object.keys(steps).length > 0) {
        out[field] = steps;
      }
      continue;
    }
    out[field] = value;
  }
  return out;
}

/** The file's text for `content` (the engine's `write`): `jarvis` first, then `flows` and `labelRules`, every map's keys sorted, two-space indent, a last newline. */
export function writeFlowFile(content: FileContent): string {
  const flows = sortedKeys(Object.fromEntries(Object.entries(content.flows).map(([id, patch]) => [id, leaveOutUnset(patch)])));
  const out = { jarvis: FILE_VERSION, flows, ...(content.labelRules === null ? {} : { labelRules: content.labelRules.map(({ label, flow }) => ({ label, flow })) }) };
  return `${JSON.stringify(out, null, 2)}\n`;
}

/** The content of `layer` a flow file may hold (Export, the engine's `from_layer`): its flows without step 2, and its label rules. */
export function fileOfLayer(layer: FlowLayer): FileContent {
  const flows = Object.fromEntries(
    Object.entries(layer.flows).map(([id, patch]) => {
      const steps = { ...patch.steps };
      delete steps.rate;
      return [id, { ...patch, steps }];
    }),
  );
  return { flows: structuredClone(flows), labelRules: structuredClone(layer.labelRules) };
}


/**
 * A repository's flow History (the engine's `flow_history::versions`): each taken `flows` doc of `repo`, newest first,
 * its changes against the version before it (the oldest against the built-in flows), its time when Jarvis took it, by
 * `desktop` (a `flows` doc carries no device name).
 */
export function flowVersions(inbox: Iterable<InboxEntry>, repo: string): FlowVersion[] {
  const saved = [...inbox].filter((entry): entry is Extract<InboxEntry, { kind: "flows" }> => entry.kind === "flows" && entry.doneAt !== null && entry.repo === repo).toSorted(byTaking);
  let before = emptyLayer();
  const listed = saved.map((entry) => {
    const version: FlowVersion = { doc: entry.id, at: entry.doneAt ?? entry.at, by: "desktop", changes: layerChanges(before, entry.layer) };
    before = entry.layer;
    return version;
  });
  return listed.reverse();
}

/** Each value of `flow` that differs from its built-in flow (Compare with default; a user flow against its kind's base). */
export function compareWithDefault(flow: ResolvedFlow): FlowChange[] {
  const base = resolveFlow(isBuiltInFlow(flow.id) ? flow.id : flow.kind === "code" ? "feature" : flow.kind, []);
  return base === null ? [] : flowDifferences(base, flow);
}

// ---------------------------------------------------------------------------------------------------------------------
// The fake's read of a pasted file, and the answers of `flows.import` and `flows.restore`.

/** The keys a flow file may never hold, anywhere: a permission or an allow list (D18). */
const PERMISSION_KEYS = ["permissionMode", "permissions", "permission", "allowList", "allow"];

/** The line (from 1) of the first `"key":` in `text`, else 1. */
function lineOf(text: string, key: string): number {
  const at = text.indexOf(`"${key}"`);
  return at < 0 ? 1 : text.slice(0, at).split("\n").length;
}

/** Why the key `key` at `path` may not be in a flow file (the engine's `refused_key`); null when it may. */
function refusedKey(path: readonly string[], key: string): string | null {
  if (key === "shared") {
    return '"shared": Rate and ask is the same in every flow; Jarvis sets it, not the flow file';
  }
  if (PERMISSION_KEYS.includes(key)) {
    return `"${key}": a flow file holds no permission or allow list`;
  }
  return path.length === 3 && path[0] === "flows" && path[2] === "steps" && key === "rate" ? '"rate": step 2, Rate and ask, is the same in every flow; Jarvis sets it, not the flow file' : null;
}

/** The first refused key in `value`, with its line. */
function refusalIn(text: string, value: unknown, path: readonly string[] = []): { line: number; why: string } | null {
  if (typeof value !== "object" || value === null) {
    return null;
  }
  for (const [key, inner] of Object.entries(value)) {
    const why = Array.isArray(value) ? null : refusedKey(path, key);
    if (why !== null) {
      return { line: lineOf(text, key), why };
    }
    const deeper = refusalIn(text, inner, [...path, Array.isArray(value) ? "[]" : key]);
    if (deeper !== null) {
      return deeper;
    }
  }
  return null;
}

/** A step change that sets nothing. */
const UNSET: StepPatch = { on: null, decides: null, model: null, instructions: null, prompt: null, runWhen: null, ifFails: null, options: null };

/** A flow patch as read: every field there, a missing one none. */
function patchOf(value: Partial<FlowPatch>): FlowPatch {
  const steps = Object.fromEntries(Object.entries(value.steps ?? {}).map(([step, patch]) => [step, Object.assign({}, UNSET, patch)]));
  // An own step's settings may leave out what is none (serde reads a missing `Option` as none).
  const own = value.own?.map((step) => ({ ...step, settings: Object.assign({ model: null, instructions: null, prompt: null }, step.settings) })) ?? null;
  return { name: value.name ?? null, kind: value.kind ?? null, steps, own };
}

/** The fake's read of a pasted flow file: its content, or the line and why it does not read. */
export function readFlowFile(text: string): { ok: true; content: FileContent } | { ok: false; line: number; why: string } {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch (error) {
    const message = error instanceof Error ? error.message : "not JSON";
    const at = /position (\d+)/.exec(message);
    const line = /line (\d+)/.exec(message)?.[1] ?? (at === null ? String(text.split("\n").length) : String(text.slice(0, Number(at[1])).split("\n").length));
    return { ok: false, line: Number(line), why: message };
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return { ok: false, line: 1, why: "a flow file is one JSON object" };
  }
  const refused = refusalIn(text, value);
  if (refused !== null) {
    return { ok: false, ...refused };
  }
  const file = value as { jarvis?: unknown; flows?: Record<string, Partial<FlowPatch>>; labelRules?: LabelRule[] | null };
  if (file.jarvis === undefined) {
    return { ok: false, line: 1, why: `the file names no version: it starts with "jarvis": ${FILE_VERSION}` };
  }
  if (file.jarvis !== FILE_VERSION) {
    return { ok: false, line: lineOf(text, "jarvis"), why: `the file's version is ${JSON.stringify(file.jarvis)}; this Jarvis reads version ${FILE_VERSION}` };
  }
  const flows = Object.fromEntries(Object.entries(file.flows ?? {}).map(([id, patch]) => [id, patchOf(patch)]));
  return { ok: true, content: { flows, labelRules: file.labelRules ?? null } };
}

/**
 * Each file flow whose id the layer of `layers` that fixes its kind (the lowest that names one, `flow::kind_fixed_by`)
 * holds with another kind, left out of `content` and named, its label rules with it (`leave_out_other_kinds`, R36).
 */
function leaveOutOtherKinds(content: FileContent, layers: readonly SourcedLayer[]): string[] {
  const leftOut: string[] = [];
  for (const [id, patch] of Object.entries(content.flows)) {
    const fixed = patch.kind === null ? undefined : layers.find(({ layer }) => layer.flows[id]?.kind != null)?.layer.flows[id]?.kind;
    if (fixed != null && fixed !== patch.kind) {
      leftOut.push(`${patch.name ?? id} in the file has the id of your flow ${resolveFlow(id, layers)?.name ?? id}, with another kind`);
      delete content.flows[id];
      if (content.labelRules !== null) {
        content.labelRules = content.labelRules.filter((rule) => rule.flow !== id);
      }
    }
  }
  return leftOut;
}

/** The layers under `repo`'s own (My defaults': the fake holds no accepted flow file), and its own layer now. */
const repoStack = (inbox: readonly InboxEntry[], repo: string) => ({ below: layersOf(inbox, null), now: layersOf(inbox, repo) });

/**
 * `flows.import`'s answer (the engine's `flow_file::import`): the file read; each flow that names another kind than
 * the layer fixing its id left out and named (Ruling R36); the layer the HUD stages (the repository's own layer with
 * each flow of the file in place of its patch and the file's label rules when it has some, every other local flow
 * kept: an Import never removes one); refused at line 1 with every reason the flows over My defaults break; else its
 * changes and new commands from now, over every layer (`change_from_now`).
 */
export function importOf(text: string, inbox: readonly InboxEntry[], repo: string): FlowsImport {
  const read = readFlowFile(text);
  if (!read.ok) {
    return { line: read.line, why: read.why };
  }
  const { below, now } = repoStack(inbox, repo);
  const content = structuredClone(read.content);
  const leftOut = leaveOutOtherKinds(content, now);
  const base = newestFlowsDoc(inbox, repo)?.layer ?? emptyLayer();
  const layer: FlowLayer = {
    ...structuredClone(base),
    flows: { ...structuredClone(base.flows), ...content.flows },
    labelRules: content.labelRules ?? structuredClone(base.labelRules),
    deleted: base.deleted.filter((id) => !(id in content.flows)),
  };
  const why = flowsRefusal(inbox, { kind: "flows", repo, layer, at: "", doneAt: null, note: null } as never);
  if (why !== null) {
    return { line: 1, why: why.split("\n").join("; ") };
  }
  const then: SourcedLayer[] = [...below, { source: "setHere", layer }];
  return { changes: stackChanges(now, then), newCommands: stackNewCommands(now, then), leftOut, layer };
}

/** The saved version `version` of `repo`: its taken `flows` doc; none for no such version. */
export function versionOf(inbox: Iterable<InboxEntry>, repo: string, version: string): Extract<InboxEntry, { kind: "flows" }> | null {
  return [...inbox].find((entry): entry is Extract<InboxEntry, { kind: "flows" }> => entry.kind === "flows" && entry.id === version && entry.repo === repo && entry.doneAt !== null) ?? null;
}

/** `flows.restore`'s answer: the changes and new commands from `repo`'s flows now to the saved version `version`, over every layer. */
export function restoreOf(inbox: readonly InboxEntry[], repo: string, version: string): FlowsChange | null {
  const saved = versionOf(inbox, repo, version);
  if (saved === null) {
    return null;
  }
  const { below, now } = repoStack(inbox, repo);
  const then: SourcedLayer[] = [...below, { source: "setHere", layer: saved.layer }];
  return { changes: stackChanges(now, then), newCommands: stackNewCommands(now, then), leftOut: [] };
}
