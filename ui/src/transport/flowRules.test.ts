import { describe, expect, it } from "vitest";
import { emptyFlowPatch, emptyLayer, emptyPatch, fixedDecides, resolveFlow, takesIfFails, viewOfFlow } from "../model/flowLayers";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { FlowLayer } from "../protocol/generated/FlowLayer";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import { flowsRefusal, previewOf } from "./flowRules";

const AT = "2026-11-22T09:00:00.000Z";

/** A `flows` doc of acme/demo whose layer is `layer`. */
function flowsDoc(layer: FlowLayer): InboxEntry {
  return { id: "1-flows", kind: "flows", repo: "acme/demo", layer, restores: null, imported: false, at: AT, doneAt: null, note: null } as unknown as InboxEntry;
}

describe("the fixed values of the engine's flow.rs (Rulings R7 and R8)", () => {
  it("steps_1_and_2_are_fixed_automatic_and_4b_fixed_ask_me", () => {
    expect(fixedDecides("code", "issue")).toBe("automatic");
    expect(fixedDecides("code", "rate")).toBe("automatic");
    expect(fixedDecides("code", "design")).toBe("askMe");
    expect(fixedDecides("code", "start")).toBe("askMe");
    expect(fixedDecides("code", "qa")).toBe("askMe");
    expect(fixedDecides("code", "checks")).toBeNull();
    expect(fixedDecides("code", "cleanUp")).toBeNull();
    // A step its kind does not have is not fixed.
    expect(fixedDecides("brainstorm", "issue")).toBeNull();
    expect(fixedDecides("research", "report")).toBe("askMe");
  });

  it("if_it_fails_is_taken_only_by_steps_7_8_9_11_and_12_of_a_code_flow", () => {
    const taking = ["implement", "checks", "review", "publish", "follow"] as const;
    for (const step of taking) {
      expect(takesIfFails("code", step)).toBe(true);
    }
    for (const step of ["issue", "rate", "claim", "design", "plan", "workspace", "qa", "merge", "afterMerge", "cleanUp"] as const) {
      expect(takesIfFails("code", step)).toBe(false);
    }
    expect(takesIfFails("research", "investigate")).toBe(false);
  });

  it("the_snapshot_marks_steps_1_2_and_4b_fixed", () => {
    const feature = viewOfFlow(resolveFlow("feature", [])!);
    const fixed = feature.steps.filter((step) => step.fixedDecides).map((step) => step.key);
    expect(fixed).toEqual(["issue", "rate", "start", "design", "qa"]);
  });

  it("the_preview_reads_the_fixed_value_not_the_stored_one", () => {
    // An old layer that set step 1 to Ask me: the engine runs it Automatic, so the preview says it runs.
    const layer: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { issue: { ...emptyPatch(), decides: "askMe" }, claim: { ...emptyPatch(), decides: "askMe" } } } } };
    const flow = resolveFlow("feature", [{ source: "setHere", layer }])!;
    const rows = previewOf(flow, "#15", { labels: [], rating: null, devServer: true }).rows;
    expect(rows.find((row) => row.key === "issue")?.verdict).toEqual({ kind: "runs" });
    expect(rows.find((row) => row.key === "claim")?.verdict).toEqual({ kind: "asksYou", why: "confirm before it runs" });
  });

  it("start_asks_only_where_a_start_card_will_ask (the engine's Ruling R46 on step 3)", () => {
    const flow = resolveFlow("feature", [])!;
    const start = (item: { batch: boolean; heldForYes: boolean }) => previewOf(flow, "#15", { labels: [], rating: null, devServer: true, item }).rows.find((row) => row.key === "start")?.verdict;
    // A loose Item under "Start after rating": it starts once rated, with no card.
    expect(start({ batch: false, heldForYes: false })).toEqual({ kind: "runs" });
    // Held for the user's Yes, or in a batch: its start card asks.
    expect(start({ batch: false, heldForYes: true })).toEqual({ kind: "asksYou", why: "you start it" });
    expect(start({ batch: true, heldForYes: false })).toEqual({ kind: "asksYou", why: "you start it" });
  });

  it("a_doc_that_changes_a_fixed_value_is_refused_with_its_reason", () => {
    const layer: FlowLayer = {
      ...emptyLayer(),
      flows: { feature: { ...emptyFlowPatch(), steps: { issue: { ...emptyPatch(), decides: "askMe" }, claim: { ...emptyPatch(), ifFails: "retry" }, checks: { ...emptyPatch(), ifFails: "retry" } } } },
    };
    const refusal = flowsRefusal([], flowsDoc(layer) as InboxDoc);
    expect(refusal).toContain("feature: who decides step 1 Read or create the issue cannot change");
    expect(refusal).toContain("feature: step 4 Claim on the board has no failure path: its If it fails is Stop");
    expect(refusal).not.toContain("Checks");
  });
});
