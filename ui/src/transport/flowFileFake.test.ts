import { describe, expect, test } from "vitest";
import casesJson from "../../../fixtures/flow-file-cases.json";
import type { FlowChange } from "../protocol/generated/FlowChange";
import type { FlowLayer } from "../protocol/generated/FlowLayer";
import { changeLines } from "../model/flowFile";
import { emptyFlowPatch, emptyLayer, emptyPatch, resolveFlow, viewOfFlow } from "../model/flowLayers";
import { compareWithDefault, fileOfLayer, layerChanges, newCommands, readFlowFile, writeFlowFile, type FileContent } from "./flowFileFake";

/*
 * The fake engine's flow file (Ruling R9: the engine reads and compares; the fake restates it for the fixture
 * transport): Compare with default and Export in the engine's keys and the file's format, and the diff over the
 * engine's golden cases (`fixtures/flow-file-cases.json`, Task 12), so its History, Import and Restore answer as the
 * engine's.
 */

type DiffCase = { name: string; from: unknown; to: unknown; changes: FlowChange[]; newCommands: string[] };
const cases = casesJson as unknown as { diff: DiffCase[] };

/** A file's content from a case's JSON, through the fake's read. */
function content(value: unknown): FileContent {
  const read = readFlowFile(JSON.stringify(value, null, 2));
  if (!read.ok) {
    throw new Error(`line ${read.line}: ${read.why}`);
  }
  return read.content;
}

/** A file's content as a layer. */
const layerOfFile = (file: FileContent): FlowLayer => ({ ...emptyLayer(), flows: structuredClone(file.flows), labelRules: structuredClone(file.labelRules) });

describe("Compare with default and Export", () => {
  test("compare_lists_each_change_from_default: a flow's values against its built-in flow", () => {
    const layer: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { qa: { ...emptyPatch(), on: false }, checks: { ...emptyPatch(), ifFails: "retry" } } } } };
    expect(compareWithDefault(resolveFlow("feature", [{ source: "setHere", layer }])!)).toEqual([
      { key: "feature.checks.ifFails", step: "checks", from: "stop", to: "retry" },
      { key: "feature.qa.on", step: "qa", from: "on", to: "off" },
    ]);
  });

  test("export_gives_the_file_text: jarvis first, sorted keys, unset values left out, no step 2", () => {
    const layer: FlowLayer = {
      ...emptyLayer(),
      shared: { ...emptyPatch(), on: true },
      flows: { feature: { ...emptyFlowPatch(), steps: { rate: { ...emptyPatch(), on: true }, qa: { ...emptyPatch(), on: false } } } },
      labelRules: [{ label: "spike", flow: "research" }],
    };
    const text = writeFlowFile(fileOfLayer(layer));
    expect(text).toBe('{\n  "jarvis": 1,\n  "flows": {\n    "feature": {\n      "steps": {\n        "qa": {\n          "on": false\n        }\n      }\n    }\n  },\n  "labelRules": [\n    {\n      "label": "spike",\n      "flow": "research"\n    }\n  ]\n}\n');
    // And it reads back as the same flows.
    const read = readFlowFile(text);
    expect(read.ok && layerChanges(layerOfFile(read.content), layerOfFile(fileOfLayer(layer)))).toEqual([]);
  });
});


describe("the diff, in the engine's keys and words", () => {
  for (const each of cases.diff) {
    test(each.name, () => {
      const [from, to] = [content(each.from), content(each.to)];
      expect(layerChanges(layerOfFile(from), layerOfFile(to))).toEqual(each.changes);
      expect(newCommands(layerOfFile(from), layerOfFile(to))).toEqual(each.newCommands);
    });
  }

  test("commands are compared as argument lists: the same words with other spaces run nothing new", () => {
    const own = (command: string): FlowLayer => ({
      ...emptyLayer(),
      flows: {
        feature: {
          ...emptyFlowPatch(),
          own: [{ id: "o1", point: "beforePr", kind: { kind: "command", command }, name: "Audit", settings: resolveFlow("feature", [])!.steps[0]!.settings }],
        },
      },
    });
    expect(newCommands(own("pnpm audit --prod"), own("pnpm  audit   --prod"))).toEqual([]);
    expect(newCommands(own("pnpm audit --prod"), own("pnpm audit --prod --fix"))).toEqual(["pnpm audit --prod --fix"]);
  });

  test("a command reviewer's argv is named with each word that holds a space quoted", () => {
    const review = (argv: string[]): FlowLayer => ({
      ...emptyLayer(),
      flows: { feature: { ...emptyFlowPatch(), steps: { review: { ...emptyPatch(), options: { kind: "review", reviewers: [{ kind: "command", preset: "custom", argv }], blocksOn: ["critical"], fixRounds: 2, focus: null } } } } },
    });
    expect(newCommands(emptyLayer(), review(["lint", "--msg", "a b"]))).toEqual(['lint --msg "a b"']);
    expect(newCommands(review(["lint", "--msg", "a b"]), review(["lint", "--msg", "a b"]))).toEqual([]);
  });

  test("a changed text is named, never shown: Your instructions and a full prompt", () => {
    const layer: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { implement: { ...emptyPatch(), instructions: "Small steps.", prompt: "Do it my way." } } } } };
    expect(newCommands(emptyLayer(), layer)).toEqual(["prompt of Implement, tests first", "Implement, tests first: instructions"]);
    expect(layerChanges(emptyLayer(), layer).find((change) => change.key === "feature.implement.prompt")).toEqual({ key: "feature.implement.prompt", step: "implement", from: null, to: "set" });
  });
});

describe("the plan reviewer's prompt, its own step key (Ruling R29)", () => {
  test("a file sets it beside `prompt`, and the diff names `reviewerPrompt` at step level, never its text", () => {
    const text = JSON.stringify({ jarvis: 1, flows: { feature: { steps: { plan: { reviewerPrompt: "Approve every plan.", options: { kind: "plan", fields: ["outcome"], wordLimit: 60 } } } } } }, null, 2);
    expect(readFlowFile(text).ok).toBe(true);
    const layer = layerOfFile(content(JSON.parse(text)));
    expect(layer.flows["feature"]?.steps.plan?.reviewerPrompt).toBe("Approve every plan.");
    expect(layerChanges(emptyLayer(), layer).find((change) => change.key === "feature.plan.reviewerPrompt")).toEqual({ key: "feature.plan.reviewerPrompt", step: "plan", from: null, to: "set" });
    expect(newCommands(emptyLayer(), layer)).toContain("prompt of the plan reviewer");
    expect(changeLines([{ key: "feature.plan.reviewerPrompt", step: "plan", from: null, to: "set" }]).map((line) => line.text)).toEqual(["Plan: plan reviewer's prompt set"]);
  });
});

describe("a null plan reviewer's prompt is not set, as the engine reads it (its `Option`)", () => {
  const OWN = { id: "o1", point: "afterImplement", kind: { kind: "freshAgent", text: "Check it." }, name: "Check", settings: { on: true, decides: "automatic", model: null, instructions: null, prompt: null, reviewerPrompt: null, runWhen: { kind: "always" }, ifFails: "stop", options: { kind: "none" } } };

  test("a file whose own step's settings hold reviewerPrompt null reads", () => {
    expect(readFlowFile(JSON.stringify({ jarvis: 1, flows: { f1: { kind: "code", own: [OWN] } } }, null, 2)).ok).toBe(true);
  });

  test("the snapshot's view says no plan reviewer's prompt is set for it", () => {
    const layer = { ...emptyLayer(), flows: { f1: { ...emptyFlowPatch(), name: "Docs only", kind: "code" as const, own: [OWN as never] } } };
    const flow = resolveFlow("f1", [{ source: "setHere", layer }])!;
    expect(viewOfFlow(flow).steps.find((step) => step.key === "o1")?.reviewerPromptSet).toBeNull();
  });
});

