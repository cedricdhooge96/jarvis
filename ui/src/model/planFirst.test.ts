import { describe, expect, test } from "vitest";
import type { InboxId } from "../protocol/generated/InboxId";
import type { ItemId } from "../protocol/generated/ItemId";
import type { Rating } from "../protocol/generated/Rating";
import type { RunWhen } from "../protocol/generated/RunWhen";
import { defaultRepoFlows } from "../transport/fixtureViews";
import { flowPlanOf, planFirstLine, planFirstOf, planWhenOf, type Flows } from "./planFirst";
import type { StoredCommand, StoredItem } from "./types";

const ID = "acme-demo-101" as ItemId;
const RATED_AT = "2026-11-12T10:00:00.000Z";

/** A rated `todo` Item with no Worker; its rating says `plan`. */
function itemOf(plan: Rating["plan"], fields: Partial<StoredItem> = {}): StoredItem {
  return {
    id: ID,
    n: 101,
    repo: "acme/demo",
    title: "Add the export button",
    class: "todo",
    flow: "feature",
    tier: "c2/high",
    ratedAt: RATED_AT,
    rating: { plan, planReason: plan === "needed" ? "A new flow across the list and the export." : "" } as Rating,
    worker: null,
    pr: null,
    ...fields,
  } as StoredItem;
}

/** A `plan` command for the Item, taken at `doneAt` (none: not taken yet) with `note`. */
function planCommand(on: boolean, doneAt: string | null, note: string | null = null, createdAt = doneAt ?? "2026-11-12T10:05:00.000Z"): StoredCommand {
  return { id: `${Date.parse(createdAt)}-command-plan` as InboxId, type: "plan", item: ID, on, status: doneAt === null ? "pending" : "done", createdAt, doneAt, note };
}

describe("planFirstOf", () => {
  test("plan_first_follows_the_rating_until_a_command", () => {
    expect(planFirstOf(itemOf("needed"), [])).toEqual({ on: true, source: "rating", reason: "A new flow across the list and the export.", started: false, pending: false });
    expect(planFirstOf(itemOf("none"), [])).toMatchObject({ on: false, source: "rating" });

    // The newest taken command wins over the rating (spec §2).
    const off = planCommand(false, "2026-11-12T10:05:00.000Z");
    expect(planFirstOf(itemOf("needed"), [off])).toMatchObject({ on: false, source: "set here" });
    const on = planCommand(true, "2026-11-12T10:06:00.000Z");
    expect(planFirstOf(itemOf("needed"), [on, off])).toMatchObject({ on: true, source: "set here" });
  });

  // User-flow P1 Task 6, P4: the flow's Plan step decides before any command, as the engine's
  // `planner::plan_first` (`PlanRule`): always or never wins over the rating's word.
  test("the_flows_plan_rule_wins_over_the_rating_until_a_command", () => {
    expect(planFirstOf(itemOf("none"), [], { when: "always", kind: "code" })).toMatchObject({ on: true, source: "flow" });
    expect(planFirstOf(itemOf("needed"), [], { when: "never", kind: "code" })).toMatchObject({ on: false, source: "flow" });
    expect(planFirstOf(itemOf("needed"), [], { when: "rating", kind: "code" })).toMatchObject({ on: true, source: "rating" });
    const off = planCommand(false, "2026-11-12T10:05:00.000Z");
    expect(planFirstOf(itemOf("none"), [off], { when: "always", kind: "code" })).toMatchObject({ on: false, source: "set here" });
    expect(planFirstLine(planFirstOf(itemOf("none"), [], { when: "always", kind: "code" })!)).toBe("the flow always plans");
    expect(planFirstLine(planFirstOf(itemOf("needed"), [], { when: "never", kind: "code" })!)).toBe("the flow never plans");
  });

  test("a command taken before the newest rating, or noted, counts for nothing (A10)", () => {
    expect(planFirstOf(itemOf("needed"), [planCommand(false, "2026-11-12T09:00:00.000Z")])).toMatchObject({ on: true, source: "rating" });
    expect(planFirstOf(itemOf("needed"), [planCommand(false, "2026-11-12T10:05:00.000Z", "the Item has started")])).toMatchObject({ on: true, source: "rating" });
  });

  test("a command on its way shows its value, pending", () => {
    expect(planFirstOf(itemOf("none"), [planCommand(true, null)])).toMatchObject({ on: true, source: "set here", pending: true });
  });

  test("the_toggle_is_disabled_once_the_item_started", () => {
    // Its own Worker, live or ended (a retry or a card's Yes would start it again with no plan),
    // or a PR (A10).
    expect(planFirstOf(itemOf("needed", { worker: { state: "working", port: 3101 } }), [])).toMatchObject({ started: true });
    expect(planFirstOf(itemOf("needed", { worker: { state: "blocked", port: null } }), [])).toMatchObject({ started: true });
    expect(planFirstOf(itemOf("needed", { worker: { state: "failed", port: null } }), [])).toMatchObject({ started: true });
    expect(planFirstOf(itemOf("needed", { worker: { state: "done", port: null } }), [])).toMatchObject({ started: true });
    expect(planFirstOf(itemOf("needed", { pr: { number: 120 } as StoredItem["pr"] }), [])).toMatchObject({ started: true });
    // An Agent (its planner among them), live or ended, is no start of the Item.
    expect(planFirstOf(itemOf("needed", { worker: { state: "working", port: null, role: "plan" } }), [])).toMatchObject({ started: false });
    expect(planFirstOf(itemOf("needed", { worker: { state: "done", port: null, role: "plan" } }), [])).toMatchObject({ started: false });
  });

  test("the toggle's line says why, and on or off in words where the switch cannot change", () => {
    const line = (fields: Partial<Parameters<typeof planFirstLine>[0]>) => planFirstLine({ on: true, source: "rating", reason: "", started: false, pending: false, ...fields });
    expect(line({})).toBe("the rating asks for a plan");
    expect(line({ on: false })).toBe("the rating asks for none");
    expect(line({ source: "set here" })).toBe("set here");
    expect(line({ pending: true })).toBe("on · sent, waits for Jarvis");
    expect(line({ started: true, pending: true })).toBe("on · the Item has started");
    expect(line({ on: false, started: true })).toBe("off · the Item has started");
  });

  test("an Item with no rating, a Research or Brainstorm Item, or one that ended has no toggle", () => {
    expect(planFirstOf(itemOf("needed", { rating: undefined }), [])).toBeNull();
    // Spec §2, P4 D5: a Research or Brainstorm Item gets no Worker, so nothing to plan; the flow's kind decides (R21).
    expect(planFirstOf(itemOf("needed", { flow: "research" }), [], { when: "never", kind: "research" })).toBeNull();
    expect(planFirstOf(itemOf("needed", { flow: "brainstorm" }), [], { when: "never", kind: "brainstorm" })).toBeNull();
    expect(planFirstOf(itemOf("needed", { class: "done" }), [])).toBeNull();
    expect(planFirstOf(itemOf("needed", { class: "skipped" }), [])).toBeNull();
  });
});

describe("flowPlanOf", () => {
  test("a user's copy of Research is of the research kind: its Item has no Plan first (R21: the kind, never the id)", () => {
    const repo = defaultRepoFlows();
    const research = repo.flows.find((flow) => flow.id === "research")!;
    const flows: Flows = { "acme/demo": { ...repo, flows: [...repo.flows, { ...research, id: "f1", name: "Investigate" }] } };
    const copy = itemOf("needed", { flow: "f1" });
    expect(flowPlanOf(flows, copy)).toEqual({ when: "never", kind: "research" });
    expect(planFirstOf(copy, [], flowPlanOf(flows, copy))).toBeNull();
    // A code flow keeps its toggle.
    expect(flowPlanOf(flows, itemOf("needed"))).toEqual({ when: "rating", kind: "code" });
    expect(planFirstOf(itemOf("needed"), [], flowPlanOf(flows, itemOf("needed")))?.on).toBe(true);
  });
});

describe("planWhenOf", () => {
  /** `acme/demo`'s built-in flows, Feature's Plan step switched `on` with `runWhen`. */
  function flowsWith(on: boolean, runWhen: RunWhen): Flows {
    const repo = defaultRepoFlows();
    const feature = repo.flows.find((flow) => flow.id === "feature")!;
    const plan = feature.steps.find((step) => step.key === "plan")!;
    plan.settings = { ...plan.settings, on, runWhen };
    return { "acme/demo": repo };
  }

  // The engine's `ResolvedFlow::plan_rule`: off never, "the rating asks" the rating's word, any other rule always.
  test("a repository's plan rule is its flow's Plan step, in any case of its name", () => {
    expect(planWhenOf(flowsWith(true, { kind: "ratingAsks" }), { repo: "ACME/Demo" })).toBe("rating");
    expect(planWhenOf(flowsWith(true, { kind: "always" }), { repo: "acme/demo" })).toBe("always");
    expect(planWhenOf(flowsWith(true, { kind: "label", label: "big" }), { repo: "acme/demo" })).toBe("always");
    expect(planWhenOf(flowsWith(false, { kind: "ratingAsks" }), { repo: "acme/demo" })).toBe("never");
  });

  test("an Item reads its own flow: Quick task plans never, a flow with no Plan step never", () => {
    const flows: Flows = { "acme/demo": defaultRepoFlows() };
    expect(planWhenOf(flows, { repo: "acme/demo", flow: "feature" })).toBe("rating");
    expect(planWhenOf(flows, { repo: "acme/demo", flow: "quick-task" })).toBe("never");
    expect(planWhenOf(flows, { repo: "acme/demo", flow: "brainstorm" })).toBe("never");
  });

  test("with no flows for the repository, or no such flow, the built-in Feature's: the rating's word", () => {
    expect(planWhenOf({}, { repo: "acme/demo" })).toBe("rating");
    expect(planWhenOf({ "acme/demo": defaultRepoFlows() }, { repo: "acme/demo", flow: "f9" })).toBe("rating");
  });
});
