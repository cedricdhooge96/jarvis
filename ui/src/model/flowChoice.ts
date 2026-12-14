/*
 * Which flow an Item runs (user-flow P4, P3's D11 lifted): the flow chip with ▾ of boards 4.1 and 4.4 and board 5.14's
 * Change flow read their choices here. The choices are the repository's flows as the snapshot carries them (the built-in
 * five, then its user flows); an Item reads Feature before the engine's proposal (the engine's `flow::of_item`). A pick
 * goes on the wire for every chip the user touched, Feature too (Task 16 M-3); an absent flow is the engine's proposal
 * (and its label rules).
 * Pure: no React, no transport.
 */
import type { FlowId } from "../protocol/generated/FlowId";
import type { FlowKind } from "../protocol/generated/FlowKind";
import type { FlowView } from "../protocol/generated/FlowView";
import type { Item } from "../protocol/generated/Item";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import { BUILT_IN_FLOWS, isBuiltInFlow, resolveFlow, viewOfFlow } from "./flowLayers";
import { hasStarted, type Flows } from "./planFirst";

/** One choice of a flow chip: the flow's id and its name. */
export type FlowChoice = { value: FlowId; label: string; kind: FlowKind };

/** The flow an Item reads before the engine's proposal (the engine's `flow::of_item`). */
export const FEATURE: FlowId = "feature";

/** The built-in flows, with no repository's layer: what a chip offers before the snapshot names the repository's. */
const BUILT_IN_CHOICES: readonly FlowChoice[] = BUILT_IN_FLOWS.flatMap((id) => {
  const flow = resolveFlow(id, []);
  return flow === null ? [] : [{ value: id, label: flow.name, kind: flow.kind }];
});

/** `repo`'s flows as the snapshot carries them (`owner/name` in any case); none when it names none. */
function repoFlows(flows: Flows, repo: string | null): FlowView[] | undefined {
  const wanted = repo?.toLowerCase();
  return wanted === undefined ? undefined : Object.entries(flows).find(([name]) => name.toLowerCase() === wanted)?.[1]?.flows;
}

/**
 * The flow `item` runs, as its repository's snapshot shows it (its name, steps and own steps); the built-in flow of that
 * id when the snapshot names none for the repository; null for a user flow it does not hold.
 */
export function itemFlow(flows: Flows, item: Pick<Item, "repo" | "flow">): FlowView | null {
  const id = flowOfItem(item);
  const shown = repoFlows(flows, item.repo);
  if (shown !== undefined && shown.length > 0) {
    return shown.find((flow) => flow.id === id) ?? null;
  }
  const builtIn = resolveFlow(id, []);
  return builtIn === null ? null : viewOfFlow(builtIn);
}

/**
 * `repo`'s flows (`owner/name` in any case) as a chip's choices, in the snapshot's order; the built-in ones without them.
 * The Review request flow is a review item's alone, and the engine refuses it for any other Item: no chip offers it.
 */
export function flowChoices(flows: Flows, repo: string | null): FlowChoice[] {
  const found = repoFlows(flows, repo);
  const all = found === undefined || found.length === 0 ? [...BUILT_IN_CHOICES] : found.map((flow) => ({ value: flow.id, label: flow.name, kind: flow.kind }));
  return all.filter((choice) => choice.kind !== "reviewRequest");
}

/** What an Item on a user flow the repository no longer has calls its flow (Task 16 M-5). */
export const DELETED_FLOW = "deleted flow";

/** The name of the flow `item` runs: its repository's name for it, "deleted flow" for a user flow it no longer has. */
export function itemFlowName(flows: Flows, item: Pick<Item, "repo" | "flow">): string {
  return itemFlow(flows, item)?.name ?? (isBuiltInFlow(flowOfItem(item)) ? (resolveFlow(flowOfItem(item), [])?.name ?? flowOfItem(item)) : DELETED_FLOW);
}

/**
 * Whether the user picked the flow `item` runs now (Task 16 M-4): a taken `changeFlow` with no note, an Add work chip
 * (`addWork.flows`) or Describe's row (`request.flow`) that named it; else it is the engine's proposal.
 */
export function flowPickedByUser(item: { id: string; flow?: FlowId }, inbox: readonly InboxEntry[]): boolean {
  const flow = flowOfItem(item);
  return inbox.some((entry) => {
    if (entry.doneAt === null || entry.note !== null) {
      return false;
    }
    switch (entry.kind) {
      case "command":
        return entry.type === "changeFlow" && entry.item === item.id && entry.flow === flow;
      case "addWork":
        return entry.refs.some((ref, at) => entry.items?.[at] === item.id && entry.flows?.[ref] === flow);
      case "request":
        return entry.item === item.id && entry.flow === flow;
      default:
        return false;
    }
  });
}

/** The name of `flow` among `choices`; its id when the repository no longer has it. */
export function flowName(choices: readonly FlowChoice[], flow: FlowId): string {
  return choices.find((choice) => choice.value === flow)?.label ?? flow;
}

/** The flow an Item runs: its own (the engine's proposal or the user's pick), else Feature. */
export function flowOfItem(item: Pick<Item, "flow"> | undefined): FlowId {
  return item?.flow ?? FEATURE;
}

/**
 * Whether the user may still change an Item's flow (board 5.14's "Before the start"; the engine's `changeFlow`, which
 * refuses once the Item started, `planner::has_started` = `hasStarted`, or took a copy of its flow, which only an Item
 * with a step has): no own Worker, no PR, no step, and not done or skipped (Task 16 M-2).
 */
export function beforeTheStart(item: Pick<Item, "class" | "step" | "worker" | "pr">): boolean {
  return !hasStarted({ worker: item.worker ?? null, pr: item.pr ?? null }) && item.step === undefined && item.class !== "done" && item.class !== "skipped";
}

