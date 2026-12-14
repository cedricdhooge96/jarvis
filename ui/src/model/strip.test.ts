import { describe, expect, test } from "vitest";
import parity from "../../../fixtures/parity.json";
import type { StepStrip } from "../protocol/generated/StepStrip";
import { markWord, STEPS, stripView } from "./strip";

/*
 * The step strip's view model (board 5.14, spec §6.2): the engine's marks as they came, each with its number, its name
 * and the words a screen reader says, and the box under them. The HUD derives no mark: it shows what the engine sent.
 */

const strips = (parity as unknown as { strips: Record<string, StepStrip>; now: string }).strips;
const NOW = Date.parse(parity.now);

describe("the step map", () => {
  test("names the sixteen steps of spec 6.2 by number, 4b the design proposals, the Research and Brainstorm steps (P4 D6) and the Review request flow's V1 and V2", () => {
    expect(Object.values(STEPS).map(({ number, name }) => `${number} ${name}`)).toEqual([
      "1 Read or create the issue",
      "2 Rate and ask",
      "3 Start",
      "4 Claim on the board",
      "4b Design proposals",
      "5 Plan",
      "6 Set up the workspace",
      "7 Implement, tests first",
      "8 Checks",
      "9 Review",
      "10 Manual QA",
      "11 Open the PR",
      "12 Follow CI and reviews",
      "13 Merge",
      "14 After the merge",
      "R1 Investigate",
      "R2 Report",
      "B1 Questions",
      "B2 Approaches",
      "B3 A short design",
      "V1 Quick read",
      "V2 Send review",
      "15 Clean up",
    ]);
  });
});

describe("stripView", () => {
  test("keeps the engine's marks and order, each named step <n> <name> <state>", () => {
    const view = stripView(strips["acme-demo-12"]!, NOW);

    expect(view.marks.map(({ number }) => number)).toEqual(["1", "2", "3", "4", "4b", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15"]);
    expect(view.marks.map(({ mark }) => mark)).toEqual([
      "done", "done", "done", "done", "skipped", "done", "done", "current", "next", "next", "asks", "next", "next", "asks", "next", "next",
    ]);
    expect(view.marks[7]?.label).toBe("step 7 Implement, tests first current");
    expect(view.marks[4]?.label).toBe("step 4b Design proposals skipped");
  });

  test("shows no mark the engine did not send: a strip with a failed step stays failed, a next step stays next", () => {
    const view = stripView(strips["acme-demo-111"]!, NOW);

    expect(view.marks.filter(({ mark }) => mark === "failed").map(({ number }) => number)).toEqual(["8"]);
    expect(view.marks.some(({ mark }) => mark === "current")).toBe(false);
  });

  test("the box says Step <n> · <name>, then agent, model, machine and the minutes on the step", () => {
    const { current } = stripView(strips["acme-demo-12"]!, NOW);

    expect(current).toEqual({ heading: "Step 7 · Implement, tests first", facts: "gh-12 · sonnet · This machine · 14 min on this step", mark: "current", limit: "within" });
  });

  test("issue #107: the box says whether its session runs above the limit, as the engine marked it", () => {
    const strip = strips["acme-demo-12"]!;
    const above: StepStrip = { ...strip, current: { ...strip.current!, model: "opus/high", aboveLimit: true } };

    expect(stripView(strip, NOW).current?.limit).toBe("within");
    expect(stripView(above, NOW).current).toMatchObject({ facts: "gh-12 · opus/high · This machine · 14 min on this step", limit: "above" });
  });

  test("leaves out an agent, a model or a machine the engine does not know", () => {
    const strip: StepStrip = { ...strips["acme-demo-12"]!, current: { ...strips["acme-demo-12"]!.current!, agent: null, model: null, machine: null } };

    expect(stripView(strip, NOW).current?.facts).toBe("14 min on this step");
  });

  test("a plan card waits: the engine names no agent, model or machine, so the box says the step and the time", () => {
    expect(stripView(strips["acme-demo-102"]!, NOW).current).toEqual({ heading: "Step 5 · Plan", facts: "9 min on this step", mark: "yours", limit: "within" });
  });

  // Task 19b (the 7b carry, board R.8): a taken-over PR's strip names its steps as board R.9's flow builder does.
  test("a review item's strip names its steps as board R.9 does", () => {
    const strip: StepStrip = {
      marks: [
        { key: "quickRead", number: "V1", mark: "done" },
        { key: "issue", number: "1", mark: "skipped" },
        { key: "workspace", number: "6", mark: "done" },
        { key: "implement", number: "7", mark: "current" },
        { key: "follow", number: "12", mark: "next" },
      ],
      current: { step: "implement", agent: "gh-482", model: "sonnet", machine: "This machine", since: parity.now },
    };
    const view = stripView(strip, NOW, undefined, "reviewRequest");
    expect(view.marks.map(({ name }) => name)).toEqual(["Quick read", "Issue", "Workspace", "Implement", "Follow CI"]);
    expect(view.current?.heading).toBe("Step 7 · Implement");
    expect(stripView(strip, NOW).marks.map(({ name }) => name)[3]).toBe("Implement, tests first");
  });

  test("counts whole minutes, never below none", () => {
    const strip = strips["acme-demo-12"]!;
    const at = (minutes: number) => stripView(strip, NOW - 14 * 60_000 + minutes * 60_000).current?.facts.split(" · ").at(-1);

    expect([at(0), at(1), at(1.9), at(-3)]).toEqual(["0 min on this step", "1 min on this step", "1 min on this step", "0 min on this step"]);
  });

  test("the box wears the mark of its step: yours at a plan card, failed at a blocked step", () => {
    expect(stripView(strips["acme-demo-102"]!, NOW).current?.mark).toBe("yours");
    expect(stripView(strips["acme-demo-111"]!, NOW).current?.mark).toBe("failed");
  });

  test("a strip with no current step has no box", () => {
    expect(stripView({ ...strips["acme-demo-12"]!, current: null }, NOW).current).toBeNull();
  });

  test("the legend names the five marks of the board, and failed only while a step has failed", () => {
    expect(stripView({ ...strips["acme-demo-12"]!, marks: strips["acme-demo-12"]!.marks.map((mark) => ({ ...mark, mark: mark.mark === "asks" ? "next" : mark.mark })) }, NOW).legend).toEqual(["done", "current", "yours", "skipped", "next"]);
    expect(stripView(strips["acme-demo-111"]!, NOW).legend).toEqual(["done", "current", "yours", "skipped", "next", "failed", "asks"]);
  });

  test("a coming step that will ask you is in the legend as 'asks' (Ruling R46), an own step as 'own' (Ruling R45)", () => {
    const asks: StepStrip = { marks: [{ key: "implement", number: "7", mark: "current" }, { key: "o1", number: "7a", mark: "next" }, { key: "merge", number: "13", mark: "asks" }], current: null };
    const view = stripView(asks, NOW, new Map([["o1", "Audit"]]));
    expect(view.legend).toEqual(["done", "current", "yours", "skipped", "next", "asks", "own"]);
    expect(view.marks.map(({ own }) => own)).toEqual([false, true, false]);
    expect(view.marks[2]?.label).toBe("step 13 Merge will ask");
  });

  test("the step that waits on the user now reads 'needs you' (Ruling R51); the engine's mark stays yours", () => {
    const view = stripView(strips["acme-demo-102"]!, NOW);
    const plan = view.marks.find(({ step }) => step === "plan")!;
    expect([plan.mark, plan.label]).toEqual(["yours", "step 5 Plan needs you"]);
    expect(markWord("yours")).toBe("needs you");
  });
});
