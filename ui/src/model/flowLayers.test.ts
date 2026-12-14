import { describe, expect, test } from "vitest";
import type { FlowLayer } from "../protocol/generated/FlowLayer";
import type { OwnStep } from "../protocol/generated/OwnStep";
import { emptyFlowPatch, emptyLayer, fixedDecides, fixedRunWhen, isBuiltInFlow, ownNumbers, resolveFlow, reviewWrite, takesIfFails, type SourcedLayer } from "./flowLayers";

/*
 * Own step numbers (D14): the HUD derives them from each step's place (`7a`, `7b`); the engine's copy of this rule went
 * (18b-T3), so these are the cases its test held: a list is taken whole from the newest layer, and the numbers follow it.
 */

const settings = { on: true, decides: "automatic" as const, model: null, instructions: null, prompt: null, runWhen: { kind: "always" as const }, ifFails: "stop" as const, options: { kind: "none" as const } };
const own = (id: string, command: string): OwnStep => ({ id, point: "afterImplement", kind: { kind: "command", command }, name: command, settings });
const layerOf = (steps: OwnStep[]): FlowLayer => ({ ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), own: steps } } });

describe("own step numbers", () => {
  test("a list is taken whole from the newest layer, and its steps are numbered from their place", () => {
    const mine: SourcedLayer = { source: "myDefault", layer: layerOf([own("o1", "npm run lint"), own("o2", "npm run e2e")]) };
    const here: SourcedLayer = { source: "setHere", layer: layerOf([own("o3", "make audit")]) };
    const flow = resolveFlow("feature", [mine, here])!;

    expect(flow.own.map((step) => step.id)).toEqual(["o3"]);
    expect(flow.ownSource).toBe("setHere");
    expect(ownNumbers(flow.own).get("o3")).toBe("7a");
    expect(flow.steps.find((step) => step.key === "o3")?.number).toBe("7a");
  });

  test("a list from one layer numbers each step by its letter, and a step it does not hold has none", () => {
    const mine: SourcedLayer = { source: "myDefault", layer: layerOf([own("o1", "npm run lint"), own("o2", "npm run e2e")]) };
    const flow = resolveFlow("feature", [mine])!;
    const numbers = ownNumbers(flow.own);

    expect(numbers.get("o1")).toBe("7a");
    expect(numbers.get("o2")).toBe("7b");
    expect(numbers.get("o3")).toBeUndefined();
  });
});

describe("the Review request flow (the engine's `flow` rules restated)", () => {
  test("it is the sixth built-in flow and lists V1 and V2 first", () => {
    expect(isBuiltInFlow("review-request")).toBe(true);
    const flow = resolveFlow("review-request", [])!;
    expect(flow.steps.map((step) => step.number)).toEqual(["V1", "V2", "1", "6", "7", "8", "11", "12", "13", "15"]);
  });

  test("V1 is fixed Automatic; the take-over steps' Run when is fixed; 7, 8, 11 and 12 take If it fails", () => {
    expect(fixedDecides("reviewRequest", "quickRead")).toBe("automatic");
    expect(fixedDecides("reviewRequest", "sendReview")).toBeNull();
    expect(fixedRunWhen("reviewRequest", "publish")).toEqual({ kind: "takenOver" });
    expect(fixedRunWhen("reviewRequest", "follow")).toEqual({ kind: "approvedOrTakenOver" });
    expect(fixedRunWhen("reviewRequest", "sendReview")).toBeNull();
    expect(fixedRunWhen("code", "publish")).toBeNull();
    expect(["implement", "checks", "publish", "follow", "merge"].map((step) => takesIfFails("reviewRequest", step as never))).toEqual([true, true, true, true, false]);
  });

  test("its four writes others see are Send review, Publish, Follow and Merge, in this flow only", () => {
    expect(["sendReview", "publish", "follow", "merge", "checks"].map((step) => reviewWrite("reviewRequest", step as never))).toEqual([true, true, true, true, false]);
    expect(reviewWrite("code", "merge")).toBe(false);
  });
});
