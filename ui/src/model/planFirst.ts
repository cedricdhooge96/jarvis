/**
 * "Plan first" on the Item panel (spec §2, A10): whether a rated Item gets a work plan before its
 * Worker, from its flow's Plan step (step 5, user-flow P4: off is never, "run when the rating asks"
 * the rating's `plan`, any other rule always; `planWhenOf`, the engine's `ResolvedFlow::plan_rule`) and
 * the newest `plan` command the engine took for it after that rating, as the engine's
 * `planner::plan_first`; and whether the Item has started, past which a command is only noted.
 * Pure: no React, no transport.
 */
import type { FlowKind } from "../protocol/generated/FlowKind";
import type { SnapshotFrame } from "../protocol/generated/SnapshotFrame";
import { byTime } from "./question";
import type { StoredCommand, StoredItem } from "./types";

/** When an Item gets a Work plan by its flow: when the rating asks, always, or never (the engine's `PlanRule`). */
export type PlanWhen = "rating" | "always" | "never";

/** Each repository's flows, as the snapshot carries them. */
export type Flows = SnapshotFrame["flows"];

/** The flow an Item reads before its proposal (the engine's `flow::of_item`). */
const FEATURE = "feature";

/** What "Plan first" reads of an Item's flow: when its Plan step plans, and the flow's kind (only a code flow has a Worker to plan for). */
export type FlowPlan = { when: PlanWhen; kind: FlowKind };

/** The built-in Feature's plan, read where the snapshot names no flow: the rating's word. */
const FEATURE_PLAN: FlowPlan = { when: "rating", kind: "code" };

/**
 * `item`'s flow (`item.flow`, Feature before the proposal) in its repository's flows (`owner/name` in any case): its
 * kind, and when its Plan step plans (off is never, "run when the rating asks" is the rating's word, any other rule
 * always, and a flow with no Plan step never). With no flows for the repository, or no such flow, the built-in
 * Feature's. The kind decides, never the id (Ruling R21): a user's copy of Research is of the research kind.
 */
export function flowPlanOf(flows: Flows, item: Pick<StoredItem, "repo" | "flow">): FlowPlan {
  const wanted = item.repo.toLowerCase();
  const repo = Object.entries(flows).find(([name]) => name.toLowerCase() === wanted)?.[1];
  const flow = repo?.flows.find((each) => each.id === (item.flow ?? FEATURE));
  if (flow === undefined) {
    return FEATURE_PLAN;
  }
  const plan = flow.steps.find((step) => step.key === "plan")?.settings;
  if (plan === undefined || !plan.on) {
    return { when: "never", kind: flow.kind };
  }
  return { when: plan.runWhen.kind === "ratingAsks" ? "rating" : "always", kind: flow.kind };
}

/** When `item` gets a Work plan by its flow's Plan step (`flowPlanOf`'s `when`). */
export function planWhenOf(flows: Flows, item: Pick<StoredItem, "repo" | "flow">): PlanWhen {
  return flowPlanOf(flows, item).when;
}

export type PlanFirst = {
  /** Whether the Item is planned first now. */
  on: boolean;
  /** Who said so: the rating's `plan`, the Item's flow (always or never), or a `plan` command sent here (taken, or on its way). */
  source: "rating" | "flow" | "set here";
  /** The rating's one sentence on why a plan is needed; empty when it needs none. */
  reason: string;
  /** The Item has its own Worker, live or ended, or a PR (A10): a command now is noted "the Item has started". */
  started: boolean;
  /** The newest `plan` command is on its way: Jarvis has not taken it yet. */
  pending: boolean;
};

/** The engine's note on a `plan` command past the Item's start (Task 7's `ITEM_HAS_STARTED`). */
export const ITEM_HAS_STARTED = "the Item has started";

/**
 * What the toggle says beside its name: why it is on or off, or why it cannot change now; a switch
 * that cannot change looks off whatever it holds, so those lines say on or off in words.
 */
export function planFirstLine({ on, source, started, pending }: PlanFirst): string {
  const state = on ? "on" : "off";
  if (started) {
    return `${state} · ${ITEM_HAS_STARTED}`;
  }
  if (pending) {
    return `${state} · sent, waits for Jarvis`;
  }
  if (source === "set here") {
    return "set here";
  }
  if (source === "flow") {
    return on ? "the flow always plans" : "the flow never plans";
  }
  return on ? "the rating asks for a plan" : "the rating asks for none";
}

/** What "Plan first" reads of an Item. */
export type PlanFirstItem = Pick<StoredItem, "id" | "class" | "worker" | "pr"> & Partial<Pick<StoredItem, "rating" | "ratedAt" | "flow">>;

/** The Classes past which nothing starts. */
const ENDED = new Set<StoredItem["class"]>(["done", "skipped"]);


/**
 * Whether the Item has its own Worker (one with no `role`: not an Agent), live or ended (a retry or a card's Yes
 * would start it again with no plan), or a PR (A10). The engine's `planner::has_started` reads the same rule.
 */
export function hasStarted(item: Pick<StoredItem, "worker" | "pr">): boolean {
  const own = item.worker !== null && item.worker.role === undefined;
  return own || item.pr !== null;
}

/**
 * The Item's "Plan first", or null where it has none: no rating yet (a command before it counts for
 * nothing, A10), an Item whose flow is not of the code kind (Research and Brainstorm have no Worker, spec §2, D5; the
 * kind, never the id, R21), or one done or skipped. The newest `plan` command for it wins over its flow's Plan step
 * (`plan.when`, `flowPlanOf`: the rating's word by default): on its way, else
 * the newest taken after the rating with no note (a noted one, "the Item has started", changed
 * nothing).
 */
export function planFirstOf(item: PlanFirstItem, commands: readonly StoredCommand[], plan: FlowPlan = FEATURE_PLAN): PlanFirst | null {
  const rating = item.rating;
  const { when, kind } = plan;
  if (rating === undefined || kind !== "code" || ENDED.has(item.class)) {
    return null;
  }
  const ratedAt = item.ratedAt === undefined ? Number.NEGATIVE_INFINITY : Date.parse(item.ratedAt);
  const mine = commands.filter((command) => command.type === "plan" && command.item === item.id && typeof command.on === "boolean");
  const pending = mine
    .filter((command) => command.doneAt === null)
    .map((command) => ({ ...command, at: command.createdAt }))
    .toSorted(byTime)
    .at(-1);
  const taken = mine
    .filter((command) => command.doneAt !== null && command.note === null && Date.parse(command.doneAt) >= ratedAt)
    .map((command) => ({ ...command, at: command.doneAt ?? command.createdAt }))
    .toSorted(byTime)
    .at(-1);
  const command = pending ?? taken;
  const bySetup = when === "rating" ? rating.plan === "needed" : when === "always";
  return {
    on: command === undefined ? bySetup : command.on === true,
    source: command !== undefined ? "set here" : when === "rating" ? "rating" : "flow",
    reason: rating.planReason,
    started: hasStarted(item),
    pending: pending !== undefined,
  };
}
