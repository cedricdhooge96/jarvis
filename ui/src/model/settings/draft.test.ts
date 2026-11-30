import { describe, expect, test } from "vitest";
import { gatewayOf, repoDoc, viewOf } from "./test-support";
import { changesOf, choose, EMPTY_DRAFT, refusal, stage } from "./draft";
import { settingsOf, type Setting } from "./settings";
import type { SettingsView } from "./view";

const settingOf = (view: SettingsView, key: string): Setting => {
  const setting = settingsOf(view).find((each) => each.key === key);
  if (!setting) {
    throw new Error(`no setting ${key}`);
  }
  return setting;
};

const FLOOR = "repo:acme/demo:workerFloor";
const PAIR = "remote.pairByItself";

describe("stage", () => {
  test("a staged value is a change, with the live value it was staged over", () => {
    const view = viewOf();
    const draft = stage(EMPTY_DRAFT, settingOf(view, PAIR), false);

    expect([...draft]).toEqual([[PAIR, { value: false, seen: true }]]);
  });

  test("staging the live value back removes the change", () => {
    const view = viewOf();
    const pair = settingOf(view, PAIR);

    expect(stage(stage(EMPTY_DRAFT, pair, false), pair, true).size).toBe(0);
    expect(stage(EMPTY_DRAFT, pair, true).size).toBe(0);
  });

  test("Use default on a value set here that equals the default is a change", () => {
    const view = viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: "c1/medium" })] });
    const draft = stage(EMPTY_DRAFT, settingOf(view, FLOOR), null);

    expect([...draft]).toEqual([[FLOOR, { value: null, seen: "c1/medium" }]]);
  });

  test("Use default on a rule at its default is no change", () => {
    expect(stage(EMPTY_DRAFT, settingOf(viewOf(), FLOOR), null).size).toBe(0);
  });

  test("setting a rule here to its default's value is a change: it no longer follows the default (Undo's way back)", () => {
    const draft = stage(EMPTY_DRAFT, settingOf(viewOf(), FLOOR), "c1/medium");

    expect([...draft]).toEqual([[FLOOR, { value: "c1/medium", seen: null }]]);
  });

  test("Use default of pair by itself stages the default's value, on: no request unsets it", () => {
    const view = viewOf({ gateway: gatewayOf({ pairByItself: false }) });

    expect(stage(EMPTY_DRAFT, settingOf(view, PAIR), null).get(PAIR)).toEqual({ value: true, seen: false });
  });

});

describe("choose", () => {
  test("choosing the default's value on a rule at its default is no change: the rule keeps following the default", () => {
    expect(choose(EMPTY_DRAFT, settingOf(viewOf(), FLOOR), "c1/medium").size).toBe(0);
  });

  test("choosing it on a rule staged elsewhere drops that change", () => {
    const setting = settingOf(viewOf(), FLOOR);

    expect(choose(choose(EMPTY_DRAFT, setting, "c2/medium"), setting, "c1/medium").size).toBe(0);
  });

  test("choosing the default's value on a rule set here to another value sets it here", () => {
    const setting = settingOf(viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: "c2/medium" })] }), FLOOR);

    expect([...choose(EMPTY_DRAFT, setting, "c1/medium")]).toEqual([[FLOOR, { value: "c1/medium", seen: "c2/medium" }]]);
  });

  test("any other choice stages as stage does", () => {
    const view = viewOf();

    expect([...choose(EMPTY_DRAFT, settingOf(view, FLOOR), "c2/medium")]).toEqual([[FLOOR, { value: "c2/medium", seen: null }]]);
    expect([...choose(EMPTY_DRAFT, settingOf(view, PAIR), false)]).toEqual([[PAIR, { value: false, seen: true }]]);
  });
});

describe("changesOf", () => {
  test("a change reads label: old → new, in the registry's order", () => {
    const view = viewOf();
    const draft = stage(stage(EMPTY_DRAFT, settingOf(view, PAIR), false), settingOf(view, FLOOR), "c2/medium");

    expect(changesOf(view, draft)).toEqual([
      {
        key: FLOOR,
        section: "repositories",
        label: "Lowest model",
        from: "default (haiku, medium)",
        to: "sonnet, medium",
        consequence: null,
        elsewhere: null,
        gone: false,
      },
      { key: PAIR, section: "remote", label: "Pair by itself", from: "on", to: "off", consequence: null, elsewhere: null, gone: false },
    ]);
  });

  test("the live value moved under a staged one: changed elsewhere, now X (Review Focus 2)", () => {
    const before = viewOf();
    const draft = stage(EMPTY_DRAFT, settingOf(before, FLOOR), "c2/medium");
    const after = viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: "c1/medium" })] });

    expect(changesOf(after, draft)[0]).toMatchObject({ from: "default (haiku, medium)", to: "sonnet, medium", elsewhere: "haiku, medium" });
  });


  test("pair by itself closes no socket: its change names no consequence (D7)", () => {
    const view = viewOf({ gateway: gatewayOf({ enabled: true, listening: true }) });

    expect(changesOf(view, stage(EMPTY_DRAFT, settingOf(view, PAIR), false))[0]?.consequence).toBeNull();
  });

  test("an empty draft has no change", () => {
    expect(changesOf(viewOf(), EMPTY_DRAFT)).toEqual([]);
  });
});

describe("refusal", () => {
  const view = viewOf();


  test("a rule takes only its own values, or its default", () => {
    const floor = settingOf(view, FLOOR);

    expect(refusal(floor, "c4/high")).toBe("Not a value of Lowest model.");
    expect(refusal(floor, "c2/medium")).toBeNull();
    expect(refusal(floor, null)).toBeNull();
  });

  test("a remote tab's raise of a bound is refused in the engine's words (Review Focus 6)", () => {
    const remote = viewOf({ role: "remote", inbox: [repoDoc("acme/demo", { workerCeiling: "c2/high" })] });
    const ceiling = settingOf(remote, "repo:acme/demo:workerCeiling");

    // Staged while the ceiling was higher, then lowered by another device: the staged value is now a raise.
    expect(refusal(ceiling, "c3/high")).toBe("a remote tab may lower the floor, the ceiling and the rater's model, not raise them");
    // Use default, of any key: only the desktop sets a value back to its default (whole-branch review I6).
    expect(refusal(ceiling, null)).toBe("set back to its default at the desktop");
    expect(refusal(settingOf(remote, FLOOR), null)).toBe("set back to its default at the desktop");
    expect(refusal(ceiling, "c1/medium")).toBeNull();
    // The desktop may raise anything.
    expect(refusal(settingOf(viewOf(), "repo:acme/demo:workerCeiling"), "c4/high")).toBeNull();
  });
});
