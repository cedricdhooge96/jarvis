import { describe, expect, test } from "vitest";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Item } from "../protocol/generated/Item";
import { beforeTheStart, flowPickedByUser, itemFlowName } from "./flowChoice";
import { repoFlowsOf } from "../transport/flowRules";

const AT = "2026-11-22T09:00:00.000Z";
const NOT_STARTED: Pick<Item, "class" | "step" | "worker" | "pr"> = { class: "todo", worker: null, pr: null };

describe("before the start (the engine's changeFlow rule, Task 16 M-2)", () => {
  test("an Item that has not started may change its flow, whatever its class", () => {
    for (const itemClass of ["todo", "blocked", "chained", "resume", "umbrella"] as const) {
      expect(beforeTheStart({ ...NOT_STARTED, class: itemClass }), itemClass).toBe(true);
    }
    // An Agent (the planner) is no start of the Item's own Worker.
    expect(beforeTheStart({ ...NOT_STARTED, worker: { state: "working", port: null, role: "plan" } })).toBe(true);
  });

  test("an Item that started, took a copy of its flow, or ended may not", () => {
    expect(beforeTheStart({ ...NOT_STARTED, worker: { state: "working", port: 3101 } })).toBe(false);
    expect(beforeTheStart({ ...NOT_STARTED, pr: { number: 5, review: null, gates: ["na", "na", "na", "na"] } })).toBe(false);
    expect(beforeTheStart({ ...NOT_STARTED, step: "claim" })).toBe(false);
    expect(beforeTheStart({ ...NOT_STARTED, class: "done" })).toBe(false);
    expect(beforeTheStart({ ...NOT_STARTED, class: "skipped" })).toBe(false);
  });
});

describe("the flow's name", () => {
  test("a deleted user flow reads deleted flow, a built-in one its name (Task 16 M-5)", () => {
    const flows = { "acme/demo": repoFlowsOf([], "acme/demo") };
    expect(itemFlowName(flows, { repo: "acme/demo", flow: "f3" })).toBe("deleted flow");
    expect(itemFlowName(flows, { repo: "acme/demo", flow: "quick-fix" })).toBe("Quick fix");
    expect(itemFlowName({}, { repo: "acme/demo" })).toBe("Feature");
  });
});

describe("a flow the user picked (Task 16 M-4)", () => {
  const command = (flow: string, note: string | null = null, id = "1-command-a"): InboxEntry => ({ id, kind: "command", type: "changeFlow", item: "acme-demo-15", flow, at: AT, doneAt: AT, note }) as InboxEntry;

  test("a taken changeFlow, an Add work chip or Describe's pick is the user's", () => {
    const item = { id: "acme-demo-15", flow: "research" };
    expect(flowPickedByUser(item, [command("research")])).toBe(true);
    // Refused (a note), another flow, or none: the engine's proposal.
    expect(flowPickedByUser(item, [command("research", "the flow is fixed once the Item started")])).toBe(false);
    expect(flowPickedByUser(item, [command("quick-fix")])).toBe(false);
    expect(flowPickedByUser(item, [])).toBe(false);
    const addWork = { id: "2-addWork-a", kind: "addWork", refs: ["acme/demo#15"], hold: false, flows: { "acme/demo#15": "research" }, items: ["acme-demo-15"], at: AT, doneAt: AT, note: null } as unknown as InboxEntry;
    expect(flowPickedByUser(item, [addWork])).toBe(true);
    const request = { id: "3-request-a", kind: "request", type: "text", repo: "acme/demo", text: "x", attachments: [], flow: "research", item: "acme-demo-15", at: AT, doneAt: AT, note: null } as unknown as InboxEntry;
    expect(flowPickedByUser(item, [request])).toBe(true);
  });
});
