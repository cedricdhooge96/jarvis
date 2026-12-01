import { describe, expect, test } from "vitest";
import type { HudState } from "../../protocol/generated/HudState";
import type { InboxDoc } from "../../protocol/generated/InboxDoc";
import type { InboxEntry } from "../../protocol/generated/InboxEntry";
import type { InboxId } from "../../protocol/generated/InboxId";
import type { SnapshotFrame } from "../../protocol/generated/SnapshotFrame";
import type { LadderStep } from "../../protocol/generated/LadderStep";
import { fromStore } from "../fromStore";
import { appliedHeading, applySteps, inverse, refusedHeading, settled, stagedHeading, stopLines, undoneHeading, type ApplyStep } from "./apply";
import { EMPTY_DRAFT, stage, type Draft } from "./draft";
import { gatewayOf, repoDoc, viewOf } from "./test-support";
import { settingsOf, type Setting, type SettingValue } from "./settings";
import { settingsViewOf, type SettingsView } from "./view";

const NOW = Date.parse("2026-11-10T10:00:00.000Z");
const AT = new Date(NOW).toISOString();

const settingOf = (view: SettingsView, key: string): Setting => {
  const setting = settingsOf(view).find((each) => each.key === key);
  if (!setting) {
    throw new Error(`no setting ${key}`);
  }
  return setting;
};

/** `view`'s draft with each of `values` staged. */
const staged = (view: SettingsView, values: Record<string, SettingValue>): Draft =>
  Object.entries(values).reduce((draft, [key, value]) => stage(draft, settingOf(view, key), value), EMPTY_DRAFT);

const docOf = (step: ApplyStep | undefined): InboxDoc => {
  if (step?.send.kind !== "doc") {
    throw new Error("not a doc step");
  }
  return step.send.doc;
};

/** The repositories of the open batches. */
const LIVE = ["acme/demo", "acme/tools"];

describe("applySteps", () => {
  test("one step per target: each repoSettings doc by repository name, gateway.set last; no settings doc (Ruling R4)", () => {
    const view = viewOf({ batchRepos: LIVE });
    const draft = staged(view, {
      "remote.pairByItself": false,
      "repo:acme/tools:workerFloor": "c2/medium",
      "repo:acme/demo:workerCeiling": "c2/high",
    });

    const steps = applySteps(view, draft, NOW);

    expect(steps.map((step) => step.keys)).toEqual([["repo:acme/demo:workerCeiling"], ["repo:acme/tools:workerFloor"], ["remote.pairByItself"]]);
    expect(steps.map((step) => (step.send.kind === "doc" ? step.send.doc.kind : step.send.request.type))).toEqual([
      "repoSettings",
      "repoSettings",
      "gateway.set",
    ]);
  });


  test("a repoSettings doc is the repository's whole layer: the staged keys over the live ones, Use default left out", () => {
    const view = viewOf({ batchRepos: LIVE, inbox: [repoDoc("acme/demo", { workerFloor: "c2/medium", workerCeiling: "c4/high" })] });

    expect(docOf(applySteps(view, staged(view, { "repo:acme/demo:workerCeiling": null }), NOW)[0])).toEqual({
      kind: "repoSettings",
      repo: "acme/demo",
      workerFloor: "c2/medium",
      at: AT,
      doneAt: null,
      note: null,
    });
  });

  test("gateway.set sends pair by itself alone: turning it on and off are actions, and a turn-on in flight stays (D7)", () => {
    const view = viewOf({ gateway: gatewayOf({ enabled: true, port: 18800 }) });

    expect(applySteps(view, staged(view, { "remote.pairByItself": false }), NOW)).toEqual([
      { keys: ["remote.pairByItself"], send: { kind: "request", request: { type: "gateway.set", pairByItself: false, devicesChangeWhatRuns: false } } },
    ]);
  });

  test("issue #10: gateway.set sends the switch for paired devices beside pair by itself, each as staged or stored", () => {
    const view = viewOf({ gateway: gatewayOf({ enabled: true, port: 18800 }) });

    expect(applySteps(view, staged(view, { "remote.devicesChangeWhatRuns": true }), NOW)).toEqual([
      { keys: ["remote.devicesChangeWhatRuns"], send: { kind: "request", request: { type: "gateway.set", pairByItself: true, devicesChangeWhatRuns: true } } },
    ]);
  });


  test("a remote tab, or a view with no gateway, sends no gateway.set (Review Focus 5)", () => {
    const draft = staged(viewOf(), { "remote.pairByItself": false });

    expect(applySteps(viewOf({ role: "remote" }), draft, NOW)).toEqual([]);
    expect(applySteps(viewOf({ gateway: null }), draft, NOW)).toEqual([]);
  });


  test("an empty draft has no step", () => {
    expect(applySteps(viewOf(), EMPTY_DRAFT, NOW)).toEqual([]);
  });
});

describe("settled", () => {



  test("a device whose clock runs behind another's settles once the engine took its docs last (W3)", () => {
    // Read as the HUD reads a snapshot: `fromStore` and the Settings view over its inbox.
    const state = { run: LIVE, items: {}, questions: {} } as unknown as HudState;
    const viewAt = (inbox: InboxEntry[]) =>
      settingsViewOf({ snapshot: { inbox } as unknown as SnapshotFrame, stored: fromStore(state, inbox), role: "desktop" });
    // Device A, its clock a minute ahead, wrote a floor and a ceiling; the engine took them at 09:59:30.
    const ahead = [
      repoDoc("acme/tools", { workerFloor: "c2/medium", doneAt: "2026-11-10T09:59:30.000Z" }, "2026-11-10T10:01:00.000Z"),
      repoDoc("acme/demo", { workerCeiling: "c2/high", doneAt: "2026-11-10T09:59:30.000Z" }, "2026-11-10T10:01:00.000Z"),
    ];
    const before = viewAt(ahead);
    const draft = staged(before, { "repo:acme/tools:workerFloor": "c1/medium", "repo:acme/demo:workerCeiling": "c4/high" });
    const steps = applySteps(before, draft, NOW);
    expect(steps).toHaveLength(2);
    // Device B writes at 10:00:00 by its clock, before A's `at`; the engine takes B's docs after A's.
    const taken = steps.map((step, k) => {
      const doc = docOf(step);
      return { ...doc, id: `${NOW}-${doc.kind}-b${k}` as InboxId, doneAt: "2026-11-10T10:00:00.100Z" } as InboxEntry;
    });
    const after = viewAt([...ahead, ...taken]);

    for (const step of steps) {
      expect(settled(after, step, draft)).toEqual({ left: step.keys, reason: null });
    }
  });

  test("a repository's Use default settles once the rule reads its default", () => {
    const view = viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: "c1/medium" })] });
    const draft = staged(view, { "repo:acme/demo:workerFloor": null });
    const [step] = applySteps(view, draft, NOW);
    if (!step) {
      throw new Error("no step");
    }

    expect(settled(view, step, draft)).toEqual({ left: [], reason: null });
    expect(settled(viewOf({ inbox: [repoDoc("acme/demo", {}, "2026-11-10T10:00:00.000Z")] }), step, draft)).toEqual({
      left: ["repo:acme/demo:workerFloor"],
      reason: null,
    });
  });

  test("gateway.set settles on the stored switch, whether or not it listens yet", () => {
    const view = viewOf();
    const draft = staged(view, { "remote.pairByItself": false });
    const [step] = applySteps(view, draft, NOW);
    if (!step) {
      throw new Error("no step");
    }

    expect(settled(viewOf({ gateway: gatewayOf({ pairByItself: false, enabled: true, listening: false, error: "address in use" }) }), step, draft)).toEqual({
      left: ["remote.pairByItself"],
      reason: null,
    });
  });

});

describe("inverse", () => {
  test("Undo stages the values the applied changes replaced", () => {
    const before = viewOf({ inbox: [repoDoc("acme/demo", { workerCeiling: "c2/high" })] });
    const applied = staged(before, { "remote.pairByItself": false, "repo:acme/demo:workerFloor": "c2/medium", "repo:acme/demo:workerCeiling": null });
    const after = viewOf({ gateway: gatewayOf({ pairByItself: false }), inbox: [repoDoc("acme/demo", { workerFloor: "c2/medium" }, "2026-11-10T10:00:00.000Z")] });

    const { draft, cannot, elsewhere } = inverse(after, applied, before);

    expect(elsewhere).toEqual([]);
    expect([...draft]).toEqual([
      ["remote.pairByItself", { value: true, seen: false }],
      ["repo:acme/demo:workerFloor", { value: null, seen: "c2/medium" }],
      ["repo:acme/demo:workerCeiling", { value: "c2/high", seen: null }],
    ]);
    expect(cannot).toEqual([]);
  });

  test("a remote tab's Undo of a lowered bound keeps it: the engine would refuse the raise back (Review Focus 6)", () => {
    const before = viewOf({ role: "remote", inbox: [repoDoc("acme/demo", { workerCeiling: "c3/high", workerFloor: "c1/medium" })] });
    const applied = staged(before, { "repo:acme/demo:workerCeiling": "c2/high" });
    const after = viewOf({ role: "remote", inbox: [repoDoc("acme/demo", { workerCeiling: "c2/high", workerFloor: "c1/medium" }, "2026-11-10T10:00:00.000Z")] });

    const { draft, cannot } = inverse(after, applied, before);

    // The ceiling cannot be raised from here.
    expect([...draft.keys()]).toEqual([]);
    expect(cannot).toEqual([{ key: "repo:acme/demo:workerCeiling", line: "Highest model stays sonnet, high: a remote tab may lower it, not raise it" }]);
  });

  test("a remote tab's Undo of a change from default keeps it: only the desktop sets a value back to its default (whole-branch review I6)", () => {
    const before = viewOf({ role: "remote", inbox: [] });
    const applied = staged(before, { "repo:acme/demo:workerCeiling": "c2/high" });
    const after = viewOf({ role: "remote", inbox: [repoDoc("acme/demo", { workerCeiling: "c2/high" }, "2026-11-10T10:00:00.000Z")] });

    const { draft, cannot } = inverse(after, applied, before);

    expect([...draft.keys()]).toEqual([]);
    expect(cannot).toEqual([{ key: "repo:acme/demo:workerCeiling", line: "Highest model stays sonnet, high: set back to its default at the desktop" }]);
  });

  test("Undo of Use default on a rule set here to its default's value sets it here again", () => {
    const before = viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: "c1/medium" })] });
    const applied = staged(before, { "repo:acme/demo:workerFloor": null });
    const after = viewOf({ inbox: [repoDoc("acme/demo", {}, "2026-11-10T10:00:00.000Z")] });

    expect([...inverse(after, applied, before).draft]).toEqual([["repo:acme/demo:workerFloor", { value: "c1/medium", seen: null }]]);
  });

  test("Undo puts back what the Apply replaced, not what was seen at staging: a value another device set meanwhile", () => {
    const floor = (value: LadderStep, at = "2026-11-10T09:00:00.000Z") => viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: value }, at)] });
    const staging = floor("c1/medium");
    const applied = staged(staging, { "repo:acme/demo:workerFloor": "c3/medium" });
    // Another device set sonnet before this Apply; the Apply then made it opus.
    const before = floor("c2/medium", "2026-11-10T09:30:00.000Z");
    const after = floor("c3/medium", "2026-11-10T10:00:00.000Z");

    expect(inverse(after, applied, before)).toEqual({
      draft: new Map([["repo:acme/demo:workerFloor", { value: "c2/medium", seen: "c3/medium" }]]),
      cannot: [],
      elsewhere: ["Lowest model went back to sonnet, medium, which another device had set."],
    });
  });

  test("a value another device set after the Apply is written over, and Undo says so", () => {
    const floor = (value: LadderStep, at = "2026-11-10T09:00:00.000Z") => viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: value }, at)] });
    const before = floor("c1/medium");
    const applied = staged(before, { "repo:acme/demo:workerFloor": "c3/medium" });
    // The Apply made it opus; another device then set sonnet.
    const after = floor("c2/medium", "2026-11-10T10:30:00.000Z");

    expect(inverse(after, applied, before)).toEqual({
      draft: new Map([["repo:acme/demo:workerFloor", { value: "c1/medium", seen: "c2/medium" }]]),
      cannot: [],
      elsewhere: ["Lowest model went back to haiku, medium over sonnet, medium, which another device set after the Apply."],
    });
  });

  test("a value another device set that Undo leaves as it is is not named: it sends nothing for it", () => {
    const floor = (value: LadderStep, at = "2026-11-10T09:00:00.000Z") => viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: value }, at)] });
    const staging = floor("c1/medium");
    const applied = staged(staging, { "repo:acme/demo:workerFloor": "c3/medium" });
    const before = floor("c2/medium", "2026-11-10T09:30:00.000Z");

    // Since the Apply another device put back sonnet: nothing to send.
    expect(inverse(floor("c2/medium", "2026-11-10T10:30:00.000Z"), applied, before)).toEqual({ draft: EMPTY_DRAFT, cannot: [], elsewhere: [] });
  });


});

describe("the Apply bar's words", () => {
  test("its heading: staged, applied, undone with what Undo kept, and the engine's refusals", () => {
    expect([stagedHeading(1), stagedHeading(2), appliedHeading(2)]).toEqual(["1 change not applied", "2 changes not applied", "2 changes applied"]);
    expect([undoneHeading(1, 0), undoneHeading(2, 1), undoneHeading(0, 1)]).toEqual(["1 change undone", "2 changes undone · 1 kept", "Nothing undone · 1 kept"]);
    expect([refusedHeading(1, 2), refusedHeading(2, 2), refusedHeading(1, 0)]).toEqual(["The engine refused 1 of 2", "The engine refused 2 of 2", "Not applied"]);
  });

  test("a stopped Apply names what went through and what did not, the setting's name once", () => {
    const note = "Max ratings cannot go below the 9 the Run used";
    expect(stopLines(["Agents at once"], ["Max ratings"], note)).toEqual(["Applied: Agents at once.", "Not applied: Max ratings cannot go below the 9 the Run used."]);
    expect(stopLines([], ["Max ratings"], "the engine did not take this change")).toEqual(["Not applied: Max ratings: the engine did not take this change."]);
    expect(stopLines([], ["Remote HUD", "Port"], "the engine is restarting.")).toEqual(["Not applied: Remote HUD, Port: the engine is restarting."]);
    // A reason that names every setting it holds back is not led by their names again.
    expect(stopLines([], ["Max ratings", "Max starts"], "Max ratings cannot go below the 9 the Run used; Max starts cannot go below the 3 the Run used")).toEqual([
      "Not applied: Max ratings cannot go below the 9 the Run used; Max starts cannot go below the 3 the Run used.",
    ]);
  });
});
