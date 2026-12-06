import { describe, expect, test } from "vitest";
import { deviceOf, gatewayOf, repoDoc, viewOf } from "./test-support";
import { currentOf, settingsOf, type Setting } from "./settings";
import { SETUP_ROWS } from "./setupRows";

/** The Setup rows the Repositories section shows: all of them (the permission mode and the allow list since user-flow P2 Task 13). */
const SHOWN_SETUP_ROWS = SETUP_ROWS;

const byKey = (settings: readonly Setting[], key: string): Setting => {
  const setting = settings.find((each) => each.key === key);
  if (!setting) {
    throw new Error(`no setting ${key}`);
  }
  return setting;
};

/** A repository's settings since user-flow P4: the Workers' floor and ceiling (the rest moved into the flows). */
const RULES = ["workerFloor", "workerCeiling"];

/** The engine's labels for Claude, as a snapshot carries them. */
const CLASSES = { c1: "haiku", c2: "sonnet", c3: "opus", c4: "fable" };

describe("settingsOf", () => {


  test("a remote tab has no Remote HUD setting (Review Focus 5), nor a view with no gateway", () => {
    expect(settingsOf(viewOf({ role: "remote" })).filter((setting) => setting.section === "remote")).toEqual([]);
    expect(settingsOf(viewOf({ gateway: null })).filter((setting) => setting.section === "remote")).toEqual([]);
  });

  test("a repository a repoSettings doc names has its rules with no Run", () => {
    const settings = settingsOf(viewOf({ batchRepos: [], inbox: [repoDoc("acme/tools", { workerFloor: "c2/medium" })] }));

    expect(settings.filter((setting) => setting.section === "repositories").map((setting) => setting.key)).toEqual([
      ...SHOWN_SETUP_ROWS.map((row) => `setup:acme/tools:${row}`),
      ...RULES.map((rule) => `repo:acme/tools:${rule}`),
    ]);
  });

  test("a rule reads its default, or the value set here", () => {
    const settings = settingsOf(viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: "c2/medium" })] }));
    const floor = byKey(settings, "repo:acme/demo:workerFloor");
    const ceiling = byKey(settings, "repo:acme/demo:workerCeiling");

    expect(floor).toMatchObject({ section: "repositories", crumb: "REPOSITORIES › acme/demo", label: "Lowest model", live: "c2/medium", fallback: "c1/medium", source: "set" });
    expect(ceiling).toMatchObject({ live: "c3/high", fallback: "c3/high", source: "default" });
    // The repository's rule for new Items is gone (Ruling R32), and the five rules and the rater's settings went
    // into the flows (user-flow P4).
    expect(settings.some((each) => each.key === "repo:acme/demo:newItems" || each.key === "repo:acme/demo:conflict")).toBe(false);
    expect(floor.show("c2/medium")).toBe("sonnet, medium");
    expect(floor.show(null)).toBe("default (haiku, medium)");
  });


  test("Limits and usage holds agents, builds and model calls at once per machine, the three usage rules and the rate card's threshold, no cap (board 5.16)", () => {
    const limits = settingsOf(viewOf()).filter((setting) => setting.section === "limits");
    expect(limits.map(({ key, label, live, source }) => [key, label, live, source])).toEqual([
      ["agents:local", "Agents at once on local", 2, "default"],
      ["builds:local", "Builds at once on local", null, "default"],
      ["calls:local", "Model calls at once on local", 4, "default"],
      ["usage.askAbove.on", "Ask before a start", true, "default"],
      ["usage.askAbove", "Ask before a start above", 80, "default"],
      ["usage.holdNewAbove.on", "Hold new Items", true, "default"],
      ["usage.holdNewAbove", "Hold new Items above", 80, "default"],
      ["usage.holdAbove.on", "Hold all starts", true, "default"],
      ["usage.holdAbove", "Hold all starts above", 95, "default"],
      ["usage.rateAskAbove", "Ask before rating more than", 10, "default"],
      ["usage.questionsAtOnce", "Rating questions at once", 4, "default"],
      ["workspace.keepWorktrees", "Keep worktrees after merge", false, "default"],
      ["workspace.agentHooks", "Agent tool hooks in Jarvis sessions", false, "default"],
    ]);
    expect(limits.every((setting) => setting.crumb === "LIMITS AND USAGE")).toBe(true);
  });

  test("the Remote HUD's settings are pair by itself, on by default, and what paired devices may change, off by default; turning it on and the port are no settings (D7, D10, issue #10)", () => {
    const settings = settingsOf(viewOf({ gateway: gatewayOf({ enabled: true, port: 18800, pairByItself: false, devices: [deviceOf("phone")] }) }));

    expect(settings.filter((setting) => setting.section === "remote").map((setting) => setting.key)).toEqual(["remote.pairByItself", "remote.devicesChangeWhatRuns"]);
    expect(byKey(settings, "remote.devicesChangeWhatRuns")).toMatchObject({ label: "Paired devices can change commands and instructions", live: false, fallback: false, source: "default" });
    // A remote tab has neither: it may not send gateway.set.
    expect(settingsOf(viewOf({ role: "remote", gateway: gatewayOf() })).filter((setting) => setting.section === "remote")).toEqual([]);
    expect(byKey(settings, "remote.pairByItself")).toMatchObject({ crumb: "REMOTE HUD", label: "Pair by itself", live: false, fallback: true, source: "set" });
    expect(byKey(settings, "remote.pairByItself").show(true)).toBe("on");
  });

  test("the_floor_and_ceiling_rows_show_their_steps_by_label", () => {
    const settings = settingsOf(viewOf({ classes: CLASSES, inbox: [repoDoc("acme/demo", { workerCeiling: "c2/high" })] }));
    const ceiling = byKey(settings, "repo:acme/demo:workerCeiling");
    const floor = byKey(settings, "repo:acme/demo:workerFloor");

    expect(ceiling).toMatchObject({ label: "Highest model", live: "c2/high", fallback: "c3/high", source: "set" });
    expect(ceiling.show("c4/high")).toBe("fable, high");
    expect(ceiling.show(null)).toBe("default (opus, high)");
    expect(floor).toMatchObject({ label: "Lowest model", live: "c1/medium", source: "default" });
    expect(floor.show("c1/medium")).toBe("haiku, medium");
  });

  test("a bound shows the provider's name, never a model the HUD names itself", () => {
    const named = byKey(settingsOf(viewOf({ classes: CLASSES })), "repo:acme/demo:workerCeiling");
    expect(named.keywords).toContain("opus, high");
    // With no snapshot's table yet, the class's own word.
    expect(byKey(settingsOf(viewOf({ classes: null })), "repo:acme/demo:workerCeiling").show("c4/high")).toBe("c4/high");
  });

  test("a remote tab's offer: the bounds only at or below what holds now", () => {
    const settings = settingsOf(viewOf({ role: "remote", inbox: [repoDoc("acme/demo", { workerCeiling: "c2/high" })] }));

    expect(byKey(settings, "repo:acme/demo:workerCeiling").offer).toEqual({ values: ["c1/medium", "c2/medium", "c2/high"], useDefault: false });
    // The desktop is offered everything: no offer.
    expect(byKey(settingsOf(viewOf()), "repo:acme/demo:workerCeiling").offer).toBeUndefined();
  });

  test("every setting has keywords to be found by", () => {
    for (const setting of settingsOf(viewOf())) {
      expect(setting.keywords.length, setting.key).toBeGreaterThan(0);
    }
  });
});

describe("currentOf", () => {
  test("a rule at its default is none; any other setting is its live value", () => {
    const settings = settingsOf(viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: "c1/medium" })] }));

    expect(currentOf(byKey(settings, "repo:acme/demo:workerCeiling"))).toBeNull();
    expect(currentOf(byKey(settings, "repo:acme/demo:workerFloor"))).toBe("c1/medium");
    expect(currentOf(byKey(settings, "remote.pairByItself"))).toBe(true);
  });
});


