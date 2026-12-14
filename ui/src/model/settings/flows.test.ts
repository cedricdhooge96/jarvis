import { describe, expect, test, vi } from "vitest";
import type { FlowLayer } from "../../protocol/generated/FlowLayer";
import type { InboxEntry } from "../../protocol/generated/InboxEntry";
import { flowCase, flowViewsOf, type FixtureFlows } from "../../transport/fixtureViews";
import { emptyFlowPatch, emptyLayer, emptyPatch } from "../flowLayers";
import { canonicalJson } from "./setupRows";
import {
  changedHere,
  flowKey,
  flowKeyOf,
  flowDescriptorOf,
  flowLayerRefusals,
  flowRefusal,
  flowSettingsOf,
  ownKey,
  layerWith,
  layerWithNewFlow,
  MY_DEFAULTS,
  newFlowId,
  newOwnStepId,
  neededBy,
  promptFills,
  repoLayerWith,
  scopeFlows,
  stepGroups,
  stepSummary,
  stepName,
  runWhenLabel,
  takesIssues,
  textLimits,
  AUTOMATIC_ELSEWHERE,
} from "./flows";
import type { BuiltInStep } from "../../protocol/generated/BuiltInStep";
import { gatewayOf, viewOf } from "./test-support";
import { STEP_FIELDS, whatRunsLocked } from "./flows";
import { unsendable } from "./rows";
import { mineKey } from "./myDefaults";
import { stagedSetup } from "./setupRows";

const REPO = "acme/site";
const at = "2026-11-18T09:30:00.000Z";
const flowsDoc = (layer: FlowLayer): InboxEntry => ({ id: "1-flows-site", kind: "flows", repo: REPO, layer, at, doneAt: at, note: null }) as InboxEntry;
const mineDoc = (fields: Record<string, unknown>): InboxEntry => ({ id: "0-myDefaults", kind: "myDefaults", at, doneAt: at, note: null, ...fields }) as InboxEntry;

/** Settings' view of acme/site with `inbox` taken and `flows`, the engine's views. */
function viewOver(inbox: InboxEntry[], flows: FixtureFlows) {
  return viewOf({ batchRepos: [REPO], inbox, flows: { [REPO]: flows.repos[REPO] ?? flows.other }, myDefaults: flows.myDefaults });
}

/** Settings' view of acme/site with `inbox` taken, its flows and My defaults as the engine shows them (`fixtures/flow-views.json`). */
function viewWith(inbox: InboxEntry[] = []) {
  return viewOver(inbox, flowViewsOf(inbox));
}

const SET_HERE: FlowLayer = {
  ...emptyLayer(),
  flows: { feature: { ...emptyFlowPatch(), steps: { implement: { ...emptyPatch(), instructions: "Mine.", prompt: "Implement my way." } } } },
};

describe("keys", () => {
  test("a flow key names its scope, flow, step and field; step 2's flow is shared", () => {
    expect(flowKey(REPO, "feature", "claim", "on")).toBe("flow:acme/site:feature:claim:on");
    expect(flowKey(REPO, "quick-fix", "rate", "options")).toBe("flow:acme/site:shared:rate:options");
    expect(flowKeyOf("flow:acme/site:feature:claim:on")).toEqual({ scope: REPO, flow: "feature", step: "claim", field: "on" });
    expect(flowKeyOf(flowKey(MY_DEFAULTS, "f2", "merge", "options"))).toEqual({ scope: MY_DEFAULTS, flow: "f2", step: "merge", field: "options" });
    expect(flowKeyOf("flow:acme/site:feature:nope:on")).toBeNull();
    expect(flowKeyOf("setup:acme/site:install")).toBeNull();
  });
});

describe("the step list", () => {
  test("a code flow's steps sit in five groups", () => {
    const feature = scopeFlows(viewWith(), REPO)[0]!;
    expect(stepGroups(feature).map((group) => [group.label, group.steps.map((step) => step.key)])).toEqual([
      ["Intake", ["issue", "rate", "start", "claim"]],
      ["Plan", ["design", "plan"]],
      ["Build", ["workspace", "implement", "checks", "review", "qa"]],
      ["Ship", ["publish", "follow", "merge"]],
      ["Finish", ["afterMerge", "cleanUp"]],
    ]);
  });

  test("the dependency words: <step> needs <step>", () => {
    const feature = scopeFlows(viewWith(), REPO)[0]!;
    expect(neededBy(feature, "merge", () => true)).toEqual(["After the merge needs Merge"]);
    expect(neededBy(feature, "implement", () => true)).toEqual(["Checks needs Implement, tests first", "Review needs Implement, tests first", "Manual QA needs Implement, tests first"]);
    expect(neededBy(feature, "merge", (step) => step !== "afterMerge")).toEqual([]);
  });

  test("Changed here counts the values set at the scope", () => {
    const feature = scopeFlows(viewWith([flowsDoc(SET_HERE)]), REPO)[0]!;
    expect(changedHere(feature, REPO)).toBe(1);
    expect(changedHere(feature, MY_DEFAULTS)).toBe(0);
  });
});

describe("the Review request flow (board R.9)", () => {
  const review = (view = viewWith(), scope = REPO) => scopeFlows(view, scope).find((flow) => flow.id === "review-request")!;
  const decidesOf = (settings: ReturnType<typeof flowSettingsOf>, scope: string, step: string) => settings.find((setting) => setting.key === `flow:${scope}:review-request:${step}:decides`)!;

  test("the Review request flow lists V1 and V2 first", () => {
    const groups = stepGroups(review());
    expect(groups.map((group) => [group.label, group.note ?? null, group.steps.map((step) => step.number)])).toEqual([
      ["Read", "Always", ["V1", "V2"]],
      ["Take over", "Runs only on a take-over", ["1", "6", "7", "8", "11"]],
      ["Ship", "After your approval or a take-over", ["12", "13"]],
      ["Finish", null, ["15"]],
    ]);
  });

  test("the steps carry board R.9's names in this flow alone", () => {
    const flow = review();
    expect(flow.steps.map((step) => stepName(flow.kind, step.key as BuiltInStep))).toEqual(["Quick read", "Send review", "Issue", "Workspace", "Implement", "Checks", "Publish", "Follow CI", "Merge", "Clean up"]);
    expect(stepName("code", "publish")).toBe("Open the PR");
    // The setting rows and the dependency words read the same names.
    const settings = flowSettingsOf(viewWith(), REPO);
    expect(settings.find((setting) => setting.key === `flow:${REPO}:review-request:publish:decides`)?.label).toBe("Review request step 11 Publish: Who decides");
    expect(neededBy(flow, "publish", () => true)).toEqual(["Follow CI needs Publish", "Merge needs Publish"]);
  });

  test("a key's words and the Apply reasons name this flow's steps by board R.9's names too", () => {
    expect(flowDescriptorOf(flowKey(REPO, "review-request", "publish", "decides"))?.label).toBe("Step 11 Publish: Who decides");
    expect(flowDescriptorOf(flowKey(REPO, "feature", "publish", "decides"))?.label).toBe("Step 11 Open the PR: Who decides");
    const view = viewWith();
    const off = [{ kind: "step" as const, flow: "review-request", step: "publish" as const, field: "on" as const, value: "false" }];
    expect(flowLayerRefusals(view, REPO, off, repoLayerWith(view, REPO, off))).toEqual([
      "Review request: Follow CI needs Publish: switch Publish on, or the step that needs it off",
      "Review request: Merge needs Publish: switch Publish on, or the step that needs it off",
    ]);
    const skip = [{ kind: "step" as const, flow: "review-request", step: "publish" as const, field: "ifFails" as const, value: stagedSetup("skip") }];
    expect(flowLayerRefusals(view, REPO, skip, repoLayerWith(view, REPO, skip))).toEqual(["Review request: Publish cannot be skipped when it fails: it is Required or an on step needs it"]);
  });

  test("each step's Run when in board R.9's short words", () => {
    const flow = review();
    expect(flow.steps.map((step) => runWhenLabel(flow.kind, step.key as BuiltInStep))).toEqual(["always", "always", "on a take-over", "on a take-over", "on a take-over", "on a take-over", "on a take-over", "after approval or take-over", "after approval or take-over", "always"]);
    expect(runWhenLabel("code", "publish")).toBeNull();
  });

  test("no issue may take this flow: the tab offers no preview on an issue", () => {
    expect(takesIssues("reviewRequest")).toBe(false);
    expect(takesIssues("code")).toBe(true);
  });

  test("each step's line says what it does for a review item", () => {
    const flow = review();
    const line = (key: string) => {
      const step = flow.steps.find((each) => each.key === key)!;
      return stepSummary(step.key as BuiltInStep, step.settings, flow.kind);
    };
    expect(line("quickRead")).toBe("A short read: summary, risk, proposed answer. Kept per head commit.");
    expect(line("sendReview")).toBe("Sends your answer to GitHub, tied to the commit that was read.");
    expect(line("issue")).toBe("No issue.");
    expect(line("publish")).toBe("Push to the bot's branch. No new PR.");
    expect(line("merge")).toBe("Squash. A taken-over PR always asks MERGE?.");
  });

  test("the take-over steps' Run when is fixed, V1 is Automatic, and 7, 8, 11 and 12 take If it fails", () => {
    const settings = flowSettingsOf(viewWith(), REPO);
    const of = (step: string, field: string) => settings.find((setting) => setting.key === `flow:${REPO}:review-request:${step}:${field}`);
    expect(of("implement", "runWhen")?.fixed).toBe("Fixed for this step");
    expect(of("implement", "runWhen")?.live).toBe(canonicalJson({ kind: "takenOver" }));
    expect(of("merge", "runWhen")?.live).toBe(canonicalJson({ kind: "approvedOrTakenOver" }));
    expect(of("quickRead", "decides")?.fixed).toBe("Fixed for this step");
    for (const step of ["implement", "checks", "publish", "follow"]) {
      expect(of(step, "ifFails")?.fixed).toBeUndefined();
    }
    expect(of("merge", "ifFails")?.fixed).toBe("Fixed for this step");
  });

  test("Send review, Publish and Merge offer Automatic only at the desktop in the repository's layer", () => {
    const writes = ["sendReview", "publish", "follow", "merge"];
    // The desktop, a repository's layer: both values, and the line that says where Automatic is set.
    const desktop = flowSettingsOf(viewWith(), REPO);
    for (const step of writes) {
      expect(decidesOf(desktop, REPO, step).offer).toBeUndefined();
      expect(decidesOf(desktop, REPO, step).note).toMatch(/^Automatic is set only here: on the desktop, in this repository's layer\./);
    }
    expect(decidesOf(desktop, REPO, "sendReview").note).toBe("Automatic is set only here: on the desktop, in this repository's layer. A phone, a flow file and My defaults cannot set it. The same holds for Publish, Follow CI and Merge in this flow.");
    expect(decidesOf(desktop, REPO, "checks").note).toBeUndefined();
    // My defaults: the engine refuses Automatic there (`flow::refusal`), on the desktop too.
    const mine = flowSettingsOf(viewWith(), MY_DEFAULTS);
    const askMe = canonicalJson("askMe");
    for (const step of writes) {
      expect(decidesOf(mine, MY_DEFAULTS, step).offer).toEqual({ values: [askMe], useDefault: true });
      expect(decidesOf(mine, MY_DEFAULTS, step).note).toBe(AUTOMATIC_ELSEWHERE);
    }
    expect(flowRefusal(decidesOf(mine, MY_DEFAULTS, "sendReview"), stagedSetup("automatic"))).toBe(AUTOMATIC_ELSEWHERE);
    expect(flowRefusal(decidesOf(mine, MY_DEFAULTS, "sendReview"), stagedSetup("askMe"))).toBeNull();
    // A paired device: refused whatever the desktop's switch says (`remote_edit::judge`).
    const remote = flowSettingsOf({ ...viewWith(), role: "remote" as const, gateway: gatewayOf({ devicesChangeWhatRuns: true }) }, REPO);
    expect(decidesOf(remote, REPO, "merge").offer).toEqual({ values: [askMe], useDefault: true });
    expect(flowRefusal(decidesOf(remote, REPO, "merge"), stagedSetup("automatic"))).toBe(AUTOMATIC_ELSEWHERE);
    // A step that writes nothing others see is the remote tab's as before.
    expect(decidesOf(remote, REPO, "checks").offer).toBeUndefined();
  });

  test("a paired device keeps an Automatic the desktop set: it may leave it as it is", () => {
    // The engine's view of a layer whose Send review the desktop set to Automatic (no flow-views case holds one).
    const view = viewWith();
    const send = review(view).steps.find((step) => step.key === "sendReview")!;
    send.settings.decides = "automatic";
    send.sources.decides = "setHere";
    const remote = flowSettingsOf({ ...view, role: "remote" as const }, REPO);
    const setting = decidesOf(remote, REPO, "sendReview");
    expect(setting.offer?.values).toEqual([canonicalJson("askMe"), canonicalJson("automatic")]);
    expect(flowRefusal(setting, stagedSetup("automatic"))).toBeNull();
  });
});

describe("the settings", () => {
  test("each field of each step is a setting, step 2 once, with its source and the layer below", () => {
    const settings = flowSettingsOf(viewWith([mineDoc({ flows: { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { merge: { ...emptyPatch(), options: { kind: "merge", method: "rebase", missingApprovals: "ask" } } } } } } })]), REPO);
    const keys = settings.map((setting) => setting.key);
    expect(keys.filter((key) => key.includes(":rate:"))).toEqual(["flow:acme/site:shared:rate:decides", "flow:acme/site:shared:rate:options", "flow:acme/site:shared:rate:ifFails", "flow:acme/site:shared:rate:instructions", "flow:acme/site:shared:rate:prompt"]);
    // Step 3 has none (D21); a Required step no switch.
    expect(keys.some((key) => key.includes(":start:"))).toBe(false);
    expect(keys).not.toContain("flow:acme/site:feature:implement:on");
    expect(keys).toContain("flow:acme/site:feature:claim:on");
    const merge = settings.find((setting) => setting.key === "flow:acme/site:feature:merge:options")!;
    // My defaults sets the method: the value reads MY DEFAULT, not set here; its layer below is the built-in one.
    expect(merge.source).toBe("default");
    expect(merge.origin?.source).toBe("my default");
    expect(merge.fallbackOrigin?.source).toBe("my default");
  });

  test("the_fixed_values_show_read_only_with_the_engines_value (Rulings R7, R8)", () => {
    // An older layer that set step 1 to Ask me and step 4's If it fails to Retry: the engine runs the fixed values.
    const old: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { issue: { ...emptyPatch(), decides: "askMe" }, claim: { ...emptyPatch(), ifFails: "retry" } } } } };
    const settings = flowSettingsOf(viewWith([flowsDoc(old)]), REPO);
    const of = (step: string, field: string) => settings.find((setting) => setting.key === `flow:acme/site:feature:${step}:${field}`);
    // Steps 1 and 2 Automatic, 4b and 10 Ask me: shown, read only, never staged.
    expect(of("issue", "decides")?.fixed).toBe("Fixed for this step");
    expect(of("issue", "decides")?.live).toBe(canonicalJson("automatic"));
    expect(settings.find((setting) => setting.key === "flow:acme/site:shared:rate:decides")?.fixed).toBe("Fixed for this step");
    expect(of("design", "decides")?.live).toBe(canonicalJson("askMe"));
    expect(of("qa", "decides")?.fixed).toBe("Fixed for this step");
    expect(of("checks", "decides")?.fixed).toBeUndefined();
    // If it fails: Stop on every step but 7, 8, 9, 11 and 12.
    expect(of("claim", "ifFails")?.fixed).toBe("Fixed for this step");
    expect(of("claim", "ifFails")?.live).toBe(canonicalJson("stop"));
    expect(of("merge", "ifFails")?.fixed).toBe("Fixed for this step");
    for (const step of ["implement", "checks", "review", "publish", "follow"]) {
      expect(of(step, "ifFails")?.fixed).toBeUndefined();
    }
  });

  test("a remote tab reads Your instructions and step 9's review settings", () => {
    const settings = flowSettingsOf({ ...viewWith(), role: "remote" }, REPO);
    const offer = (key: string) => settings.find((setting) => setting.key === key)?.offer;
    expect(offer("flow:acme/site:feature:implement:instructions")).toEqual({ values: [], useDefault: false });
    expect(offer("flow:acme/site:feature:review:options")).toEqual({ values: [], useDefault: false });
    expect(offer("flow:acme/site:feature:claim:on")).toBeUndefined();
  });

  test("issue #10: with the desktop's switch on, a remote tab changes a repository's instructions, prompts, step 9 and own steps", () => {
    const view = { ...viewWith(), role: "remote" as const, gateway: gatewayOf({ devicesChangeWhatRuns: true }) };
    const settings = flowSettingsOf(view, REPO);
    const of = (key: string) => settings.find((setting) => setting.key === key);
    expect(of("flow:acme/site:feature:implement:instructions")?.offer).toBeUndefined();
    expect(of("flow:acme/site:feature:review:options")?.offer).toBeUndefined();
    expect(of("flow:acme/site:feature:implement:prompt")?.offer).toBeUndefined();
    expect(of(ownKey(REPO, "feature"))?.choicesOnly).toBeUndefined();
    expect(whatRunsLocked(view)).toBe(false);
    // The switch off locks the flows again; the desktop is never locked.
    expect(whatRunsLocked({ ...view, gateway: gatewayOf() })).toBe(true);
    expect(whatRunsLocked({ ...view, role: "desktop", gateway: gatewayOf() })).toBe(false);
  });

  test("issue #10 follow-up: My defaults' flows follow the switch on a remote tab too", () => {
    const on = { ...viewWith(), role: "remote" as const, gateway: gatewayOf({ devicesChangeWhatRuns: true }) };
    const off = { ...on, gateway: gatewayOf() };
    const key = "flow:@mine:feature:implement:instructions";
    expect(flowSettingsOf(on, MY_DEFAULTS).find((setting) => setting.key === key)?.offer).toBeUndefined();
    expect(flowSettingsOf(off, MY_DEFAULTS).find((setting) => setting.key === key)?.offer).toEqual({ values: [], useDefault: false });
  });
});

describe("the doc", () => {
  test("the layer is the newest taken one with the staged values over it, shared kept", () => {
    const shared = { ...emptyPatch(), options: { kind: "rate" as const, model: { class: "c3" as const, effort: "high" as const }, access: "github" as const, trusted: false } };
    const view = viewWith([flowsDoc({ ...SET_HERE, shared })]);
    const layer = repoLayerWith(view, REPO, [{ kind: "step", flow: "feature", step: "claim", field: "on", value: "false" }]);
    expect(layer.shared).toEqual(shared);
    expect(layer.flows["feature"]?.steps.claim?.on).toBe(false);
    expect(layer.flows["feature"]?.steps.implement?.instructions).toBe("Mine.");
    // Reset (null) takes the value out of the layer.
    expect(layerWith(layer, [{ kind: "step", flow: "feature", step: "claim", field: "on", value: null }]).flows["feature"]?.steps.claim?.on).toBeNull();
  });

  test("each prompt set at the layer is read back before the doc goes", () => {
    const view = viewWith([flowsDoc(SET_HERE)]);
    const layer = repoLayerWith(view, REPO, []);
    expect(promptFills(scopeFlows(view, REPO), REPO, layer).map((fill) => [fill.request.flow, fill.request.step, fill.request.which, fill.what])).toEqual([["feature", "implement", "main", "Feature step 7 Implement, tests first"]]);
  });

  test("a text over 4 KiB in the layer is named, by bytes", () => {
    const layer: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { implement: { ...emptyPatch(), instructions: "é".repeat(2100) } } } } };
    expect(textLimits(layer, () => "Feature")).toEqual(["Feature step 7 Implement, tests first: Your instructions are 4.2 KiB of 4 KiB: shorten them to apply"]);
  });

  test("a step off that an on step needs holds the layer, in the dependency words", () => {
    const view = viewWith();
    const staged = [{ kind: "step" as const, flow: "feature", step: "merge" as const, field: "on" as const, value: "false" }];
    expect(flowLayerRefusals(view, REPO, staged, repoLayerWith(view, REPO, staged))).toEqual(["Feature: After the merge needs Merge: switch Merge on, or the step that needs it off"]);
  });

  test("a new flow copies the flow shown under its name, its values SET HERE, under a minted id", () => {
    const view = viewWith();
    const quickFix = scopeFlows(view, REPO).find((flow) => flow.id === "quick-fix")!;
    const { layer, id } = layerWithNewFlow(view, REPO, quickFix, "Docs only");
    expect(id).toMatch(/^f[0-9a-z]{12}$/);
    expect(layer.flows[id]).toMatchObject({ name: "Docs only", kind: "code" });
    expect(canonicalJson(layer.flows[id]?.steps.plan?.options)).toBe(canonicalJson(quickFix.steps.find((step) => step.key === "plan")?.settings.options));
  });
});

describe("the ids the HUD mints (Rulings R32, R33)", () => {
  test("a_new_flow_id_is_f_and_12_random_characters: from crypto.getRandomValues, never a counter", () => {
    const random = vi.spyOn(crypto, "getRandomValues");
    const ids = [newFlowId(), newFlowId(), newFlowId()];
    expect(random).toHaveBeenCalled();
    random.mockRestore();
    for (const id of ids) {
      expect(id).toMatch(/^f[0-9a-z]{12}$/);
    }
    expect(new Set(ids).size).toBe(3);
  });

  test("an_own_step_id_is_o_and_12_random_characters", () => {
    const random = vi.spyOn(crypto, "getRandomValues");
    const ids = [newOwnStepId(), newOwnStepId()];
    expect(random).toHaveBeenCalled();
    random.mockRestore();
    for (const id of ids) {
      expect(id).toMatch(/^o[0-9a-z]{12}$/);
    }
    expect(ids[0]).not.toBe(ids[1]);
  });

  test("every character of 0-9a-z can be drawn, each from one byte below 252 (no bias)", () => {
    // 252 = 7 × 36: a byte of 252 or more is drawn again, so each character is as likely as any other.
    const bytes = [255, 252, 0, 35, 36, 71, 251, 1, 2, 3, 4, 5, 6, 7];
    const random = vi.spyOn(crypto, "getRandomValues").mockImplementation(<T extends ArrayBufferView | null>(array: T): T => {
      const view = array as unknown as Uint8Array;
      for (let index = 0; index < view.length; index += 1) {
        view[index] = bytes.shift() ?? 0;
      }
      return array;
    });
    const id = newOwnStepId();
    random.mockRestore();
    expect(id).toMatch(/^o[0-9a-z]{12}$/);
    expect(id.slice(1, 5)).toBe("0z0z");
  });
});

describe("the fix round's rules", () => {
  test("a step panel's fields follow board 3.6: the options right after the model, Your instructions last", () => {
    expect(STEP_FIELDS).toEqual(["on", "decides", "model", "options", "runWhen", "ifFails", "instructions"]);
  });

  test("a user flow's values have no Reset, and Changed here counts built-in flows only", () => {
    const layer: FlowLayer = { ...emptyLayer(), flows: { f1: { ...emptyFlowPatch(), name: "Docs only", kind: "code" } } };
    const view = viewWith([flowsDoc(layer)]);
    const settings = flowSettingsOf(view, REPO).filter((setting) => setting.key.includes(":f1:"));
    expect(settings.length).toBeGreaterThan(0);
    expect(settings.every((setting) => setting.noReset === true)).toBe(true);
    expect(changedHere(scopeFlows(view, REPO).find((flow) => flow.id === "f1")!, REPO)).toBe(0);
  });

  test("a remote tab's Reset of step 2 that raises the rater is refused", () => {
    const shared = { ...emptyPatch(), options: { kind: "rate" as const, model: { class: "c1" as const, effort: "low" as const }, access: "facts" as const, trusted: false } };
    const view = { ...viewWith([flowsDoc({ ...emptyLayer(), shared })]), role: "remote" as const };
    const rate = flowSettingsOf(view, REPO).find((setting) => setting.key === "flow:acme/site:shared:rate:options")!;
    const draft = new Map([[rate.key, { value: null, seen: rate.live }]]);
    expect(unsendable(view, draft).map(({ why }) => why)).toEqual(["a remote tab may lower the rater, not raise it"]);
  });

  test("My defaults' lowest model above its highest is held back", () => {
    const view = viewWith();
    const draft = new Map([[mineKey("workerFloor"), { value: stagedSetup("c3/high"), seen: null }], [mineKey("workerCeiling"), { value: stagedSetup("c2/high"), seen: null }]]);
    expect(unsendable(view, draft).map(({ why }) => why)).toEqual(["the floor is above the ceiling"]);
  });
});

describe("own steps on a remote tab (D17, I3)", () => {
  const settings = { on: true, decides: "automatic" as const, model: null, instructions: null, prompt: null, runWhen: { kind: "always" as const }, ifFails: "stop" as const, options: { kind: "checks" as const, fixRounds: 3 } };
  const LINT: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), own: [{ id: "o1", point: "afterImplement", kind: { kind: "command", command: "npm run lint" }, name: "Lint", settings }] } } };

  test("an own-step list offers a remote tab no Use default, and its Reset is refused as a delete", () => {
    const view = { ...viewWith([flowsDoc(LINT)]), role: "remote" as const };
    const own = flowSettingsOf(view, REPO).find((setting) => setting.key === ownKey(REPO, "feature"))!;
    expect(own.offer).toEqual({ values: [], useDefault: false });
    // Reset puts back the layer below's list, none: the step would be deleted, which the desktop does.
    expect(flowRefusal(own, null)).toMatch(/added or deleted at the desktop/);
    // A switch of the step stays the remote tab's.
    const flipped = [{ ...LINT.flows["feature"]!.own![0]!, settings: { ...settings, on: false } }];
    expect(flowRefusal(own, canonicalJson(flipped))).toBeNull();
  });
});

describe("the layer below SET HERE comes from the engine (Ruling R41)", () => {
  // The case's accepted flow file (`fixtures/flow-views.json`): Manual QA off, Merge and After the merge off, one own
  // command step, Lint (`npm run lint`) after implement.
  const FILE_CASE = "acme/site's own layer over an accepted flow file";
  // This repository sets them on again and has no own step.
  const HERE: FlowLayer = {
    ...emptyLayer(),
    flows: { feature: { ...emptyFlowPatch(), steps: { qa: { ...emptyPatch(), on: true }, merge: { ...emptyPatch(), on: true }, afterMerge: { ...emptyPatch(), on: true } }, own: [] } },
  };
  /** acme/site with an accepted flow file `FILE` under its own layer `HERE`, as the engine sends it. */
  function viewWithFile() {
    const inbox = [flowsDoc(HERE)];
    return viewOver(inbox, flowCase(FILE_CASE));
  }

  test("Reset says it goes back to the flow file's value", () => {
    const qa = flowSettingsOf(viewWithFile(), REPO).find((setting) => setting.key === flowKey(REPO, "feature", "qa", "on"))!;
    expect(qa.fallback).toBe(canonicalJson(false));
    expect(qa.fallbackOrigin?.source).toBe("repo file");
    expect(qa.show(null)).toMatch(/\(repo file\)$/);
  });

  test("the Apply pre-check reads the flow file's value under a Reset", () => {
    const view = viewWithFile();
    const staged = [{ kind: "step" as const, flow: "feature", step: "merge" as const, field: "on" as const, value: null }];
    expect(flowLayerRefusals(view, REPO, staged, repoLayerWith(view, REPO, staged))).toEqual(["Feature: After the merge needs Merge: switch Merge on, or the step that needs it off"]);
  });

  test("Use default on the own steps puts back the flow file's steps", () => {
    const own = flowSettingsOf(viewWithFile(), REPO).find((setting) => setting.key === ownKey(REPO, "feature"))!;
    expect(JSON.parse(String(own.fallback))).toHaveLength(1);
    expect(own.fallbackOrigin?.source).toBe("repo file");
    expect(own.show(null)).toMatch(/Lint/);
  });
});
