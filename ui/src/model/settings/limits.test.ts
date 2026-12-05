import { describe, expect, test } from "vitest";
import type { HostView } from "../../protocol/generated/HostView";
import type { UsageRules } from "../../protocol/generated/UsageRules";
import { applySteps } from "./apply";
import { stage, EMPTY_DRAFT, refusal } from "./draft";
import { unsendable } from "./rows";
import { AGENT_HOOKS_KEY, agentHooksOf, agentsKey, buildsHint, buildsKey, buildsOfStep, buildsStepOf, buildsWordsWith, callsKey, holdRows, KEEP_WORKTREES_KEY, keepWorktreesOf, QUESTIONS_KEY, questionsAtOnceOf, RATE_ASK_KEY, rateAskAboveOf, ruleAtKey, ruleOnKey, usageMeters, usageRulesOf } from "./limits";
import { settingsOf } from "./settings";
import { hostOf, itemOf, settingsDoc, viewOf } from "./test-support";

const NOW = Date.parse("2026-11-10T09:00:00.000Z");
const machine = (name: string, agentsAtOnce: number): HostView => ({ ...hostOf(name), settings: { ...hostOf(name).settings, agentsAtOnce } });

describe("the usage rules", () => {
  test("they are the newest settings doc's, else the defaults; null is a rule off", () => {
    expect(usageRulesOf([])).toEqual({ askAbove: 80, holdAbove: 95, holdNewAbove: 80 });
    expect(usageRulesOf([settingsDoc({})])).toEqual({ askAbove: 80, holdAbove: 95, holdNewAbove: 80 });
    const older = settingsDoc({ usageRules: { askAbove: 70, holdAbove: 95, holdNewAbove: 80 } }, "2026-11-10T08:00:00.000Z", "a");
    const newer = settingsDoc({ usageRules: { askAbove: null, holdAbove: 90, holdNewAbove: 80 } }, "2026-11-10T09:00:00.000Z", "b");
    expect(usageRulesOf([newer, older])).toEqual({ askAbove: null, holdAbove: 90, holdNewAbove: 80 });
  });

  test("a rule off shows its switch off and its default threshold, set here", () => {
    const settings = settingsOf(viewOf({ inbox: [settingsDoc({ usageRules: { askAbove: null, holdAbove: 95, holdNewAbove: 80 } })] }));
    const of = (key: string) => settings.find((each) => each.key === key);
    expect([of(ruleOnKey("askAbove"))?.live, of(ruleOnKey("askAbove"))?.source]).toEqual([false, "set"]);
    expect([of(ruleAtKey("askAbove"))?.live, of(ruleAtKey("askAbove"))?.source]).toEqual([80, "default"]);
    expect([of(ruleAtKey("holdAbove"))?.live, of(ruleAtKey("holdAbove"))?.source]).toEqual([95, "default"]);
  });

  test("Apply writes one settings doc with both rules, the staged parts over what holds", () => {
    const view = viewOf({ inbox: [settingsDoc({ usageRules: { askAbove: 70, holdAbove: 95, holdNewAbove: 80 } })] });
    const settings = settingsOf(view);
    const holdAt = settings.find((each) => each.key === ruleAtKey("holdAbove"))!;
    const steps = applySteps(view, stage(EMPTY_DRAFT, holdAt, "90"), NOW);
    expect(steps).toEqual([
      { keys: [ruleAtKey("holdAbove")], send: { kind: "doc", doc: { kind: "settings", usageRules: { askAbove: 70, holdAbove: 90, holdNewAbove: 80 }, at: new Date(NOW).toISOString(), doneAt: null, note: null } } },
    ]);
  });

  test("issue #96: a doc stored before the new-work rule reads it at 80, and Apply sends it with the other two", () => {
    const old = settingsDoc({ usageRules: { askAbove: 70, holdAbove: 95 } as unknown as UsageRules });
    expect(usageRulesOf([old])).toEqual({ askAbove: 70, holdAbove: 95, holdNewAbove: 80 });
    const view = viewOf({ inbox: [old] });
    const newAt = settingsOf(view).find((each) => each.key === ruleAtKey("holdNewAbove"))!;
    expect([newAt.live, newAt.source, newAt.label]).toEqual([80, "default", "Hold new Items above"]);
    expect(applySteps(view, stage(EMPTY_DRAFT, newAt, "75"), NOW)).toEqual([
      { keys: [ruleAtKey("holdNewAbove")], send: { kind: "doc", doc: { kind: "settings", usageRules: { askAbove: 70, holdAbove: 95, holdNewAbove: 75 }, at: new Date(NOW).toISOString(), doneAt: null, note: null } } },
    ]);
  });

  test("a remote tab has no rule to set: the rules are limits, set at the desktop (Ruling R30)", () => {
    expect(settingsOf(viewOf({ role: "remote" })).filter((each) => each.section === "limits")).toEqual([]);
  });

  test("a threshold out of its range holds the Apply back, as a number too", () => {
    const view = viewOf();
    const holdAt = settingsOf(view).find((each) => each.key === ruleAtKey("holdAbove"))!;
    expect(unsendable(view, stage(EMPTY_DRAFT, holdAt, "120"))).toEqual([{ key: ruleAtKey("holdAbove"), label: "Hold all starts above", why: "A whole number from 1 to 100." }]);
    expect(unsendable(view, stage(EMPTY_DRAFT, holdAt, "90"))).toEqual([]);
  });

  test("a threshold is a whole number from 1 to 100", () => {
    const holdAt = settingsOf(viewOf()).find((each) => each.key === ruleAtKey("holdAbove"))!;
    expect(refusal(holdAt, "90")).toBeNull();
    expect(refusal(holdAt, "0")).toBe("A whole number from 1 to 100.");
    expect(refusal(holdAt, "101")).toBe("A whole number from 1 to 100.");
    expect(refusal(holdAt, "9 0")).toBe("A whole number from 1 to 100.");
  });
});

describe("the rate card's threshold (spec §5.4: the number is a setting)", () => {
  test("it is the newest settings doc's, else 10: the doc is a whole layer", () => {
    expect(rateAskAboveOf([])).toBe(10);
    const older = settingsDoc({ rateAskAbove: 25 }, "2026-11-10T08:00:00.000Z", "a");
    expect(rateAskAboveOf([older])).toBe(25);
    const newer = settingsDoc({ usageRules: { askAbove: 80, holdAbove: 95, holdNewAbove: 80 } }, "2026-11-10T09:00:00.000Z", "b");
    expect(rateAskAboveOf([newer, older])).toBe(10);
  });

  test("a desktop sets it; a remote tab has none (a usage limit, §10 rule 7)", () => {
    const of = (role: "desktop" | "remote") => settingsOf(viewOf({ role, inbox: [settingsDoc({ rateAskAbove: 25 })] })).find((each) => each.key === RATE_ASK_KEY);
    expect([of("desktop")?.live, of("desktop")?.source, of("desktop")?.label]).toEqual([25, "set", "Ask before rating more than"]);
    expect(of("remote")).toBeUndefined();
  });

  test("Apply writes it with the rules that hold, and a rules change keeps it", () => {
    const view = viewOf({ inbox: [settingsDoc({ usageRules: { askAbove: 70, holdAbove: 95, holdNewAbove: 80 }, rateAskAbove: 25 })] });
    const settings = settingsOf(view);
    const rate = settings.find((each) => each.key === RATE_ASK_KEY)!;
    const doc = (fields: object) => ({ kind: "settings", ...fields, at: new Date(NOW).toISOString(), doneAt: null, note: null });
    expect(applySteps(view, stage(EMPTY_DRAFT, rate, "40"), NOW)).toEqual([
      { keys: [RATE_ASK_KEY], send: { kind: "doc", doc: doc({ usageRules: { askAbove: 70, holdAbove: 95, holdNewAbove: 80 }, rateAskAbove: 40 }) } },
    ]);
    const holdAt = settings.find((each) => each.key === ruleAtKey("holdAbove"))!;
    expect(applySteps(view, stage(EMPTY_DRAFT, holdAt, "90"), NOW)).toEqual([
      { keys: [ruleAtKey("holdAbove")], send: { kind: "doc", doc: doc({ usageRules: { askAbove: 70, holdAbove: 90, holdNewAbove: 80 }, rateAskAbove: 25 }) } },
    ]);
    // Back at the default it is left out: absent is 10.
    expect(applySteps(view, stage(EMPTY_DRAFT, rate, "10"), NOW)).toEqual([
      { keys: [RATE_ASK_KEY], send: { kind: "doc", doc: doc({ usageRules: { askAbove: 70, holdAbove: 95, holdNewAbove: 80 } }) } },
    ]);
  });

  test("it is a whole number from 1 to 999", () => {
    const rate = settingsOf(viewOf()).find((each) => each.key === RATE_ASK_KEY)!;
    expect(refusal(rate, "999")).toBeNull();
    expect(refusal(rate, "0")).toBe("A whole number from 1 to 999.");
    expect(refusal(rate, "1000")).toBe("A whole number from 1 to 999.");
  });
});

describe("the rating Questions at once (issue #13)", () => {
  test("it is the newest settings doc's, else 4: the doc is a whole layer", () => {
    expect(questionsAtOnceOf([])).toBe(4);
    const older = settingsDoc({ questionsAtOnce: 2 }, "2026-11-10T08:00:00.000Z", "a");
    expect(questionsAtOnceOf([older])).toBe(2);
    const newer = settingsDoc({ rateAskAbove: 25 }, "2026-11-10T09:00:00.000Z", "b");
    expect(questionsAtOnceOf([newer, older])).toBe(4);
  });

  test("a desktop sets it; a remote tab has none (a limit, §10 rule 7)", () => {
    const of = (role: "desktop" | "remote") => settingsOf(viewOf({ role, inbox: [settingsDoc({ questionsAtOnce: 2 })] })).find((each) => each.key === QUESTIONS_KEY);
    expect([of("desktop")?.live, of("desktop")?.source, of("desktop")?.label]).toEqual([2, "set", "Rating questions at once"]);
    expect(of("remote")).toBeUndefined();
  });

  test("Apply writes it with the values that hold, and another change keeps it", () => {
    const view = viewOf({ inbox: [settingsDoc({ usageRules: { askAbove: 70, holdAbove: 95, holdNewAbove: 80 }, rateAskAbove: 25, questionsAtOnce: 2 })] });
    const settings = settingsOf(view);
    const questions = settings.find((each) => each.key === QUESTIONS_KEY)!;
    const rate = settings.find((each) => each.key === RATE_ASK_KEY)!;
    const doc = (fields: object) => ({ kind: "settings", ...fields, at: new Date(NOW).toISOString(), doneAt: null, note: null });
    expect(applySteps(view, stage(EMPTY_DRAFT, questions, "6"), NOW)).toEqual([
      { keys: [QUESTIONS_KEY], send: { kind: "doc", doc: doc({ usageRules: { askAbove: 70, holdAbove: 95, holdNewAbove: 80 }, rateAskAbove: 25, questionsAtOnce: 6 }) } },
    ]);
    expect(applySteps(view, stage(EMPTY_DRAFT, rate, "30"), NOW)).toEqual([
      { keys: [RATE_ASK_KEY], send: { kind: "doc", doc: doc({ usageRules: { askAbove: 70, holdAbove: 95, holdNewAbove: 80 }, rateAskAbove: 30, questionsAtOnce: 2 }) } },
    ]);
    // Back at the default it is left out: absent is 4.
    expect(applySteps(view, stage(EMPTY_DRAFT, questions, "4"), NOW)).toEqual([
      { keys: [QUESTIONS_KEY], send: { kind: "doc", doc: doc({ usageRules: { askAbove: 70, holdAbove: 95, holdNewAbove: 80 }, rateAskAbove: 25 }) } },
    ]);
  });

  test("it is a whole number from 1 to 20", () => {
    const questions = settingsOf(viewOf()).find((each) => each.key === QUESTIONS_KEY)!;
    expect(refusal(questions, "20")).toBeNull();
    expect(refusal(questions, "0")).toBe("A whole number from 1 to 20.");
    expect(refusal(questions, "21")).toBe("A whole number from 1 to 20.");
  });
});

describe("keep worktrees after merge (issue #114)", () => {
  test("it is off unless the newest settings doc turns it on: the doc is a whole layer", () => {
    expect(keepWorktreesOf([])).toBe(false);
    const older = settingsDoc({ keepWorktrees: true }, "2026-11-10T08:00:00.000Z", "a");
    expect(keepWorktreesOf([older])).toBe(true);
    const newer = settingsDoc({ rateAskAbove: 25 }, "2026-11-10T09:00:00.000Z", "b");
    expect(keepWorktreesOf([newer, older])).toBe(false);
  });

  test("a desktop sets it; a remote tab has none (the settings doc is the desktop's, §10 rule 7)", () => {
    const of = (role: "desktop" | "remote") => settingsOf(viewOf({ role, inbox: [settingsDoc({ keepWorktrees: true })] })).find((each) => each.key === KEEP_WORKTREES_KEY);
    expect([of("desktop")?.live, of("desktop")?.source, of("desktop")?.label]).toEqual([true, "set", "Keep worktrees after merge"]);
    expect(of("remote")).toBeUndefined();
  });

  test("Apply writes it with the values that hold, left out when off, and another change keeps it", () => {
    const view = viewOf({ inbox: [settingsDoc({ usageRules: { askAbove: 70, holdAbove: 95, holdNewAbove: 80 }, questionsAtOnce: 2 })] });
    const keep = settingsOf(view).find((each) => each.key === KEEP_WORKTREES_KEY)!;
    const doc = (fields: object) => ({ kind: "settings", ...fields, at: new Date(NOW).toISOString(), doneAt: null, note: null });
    expect(applySteps(view, stage(EMPTY_DRAFT, keep, true), NOW)).toEqual([
      { keys: [KEEP_WORKTREES_KEY], send: { kind: "doc", doc: doc({ usageRules: { askAbove: 70, holdAbove: 95, holdNewAbove: 80 }, questionsAtOnce: 2, keepWorktrees: true }) } },
    ]);
    const on = viewOf({ inbox: [settingsDoc({ usageRules: { askAbove: 80, holdAbove: 95, holdNewAbove: 80 }, keepWorktrees: true })] });
    const questions = settingsOf(on).find((each) => each.key === QUESTIONS_KEY)!;
    expect(applySteps(on, stage(EMPTY_DRAFT, questions, "6"), NOW)).toEqual([
      { keys: [QUESTIONS_KEY], send: { kind: "doc", doc: doc({ usageRules: { askAbove: 80, holdAbove: 95, holdNewAbove: 80 }, questionsAtOnce: 6, keepWorktrees: true }) } },
    ]);
    const off = settingsOf(on).find((each) => each.key === KEEP_WORKTREES_KEY)!;
    expect(applySteps(on, stage(EMPTY_DRAFT, off, false), NOW)).toEqual([
      { keys: [KEEP_WORKTREES_KEY], send: { kind: "doc", doc: doc({ usageRules: { askAbove: 80, holdAbove: 95, holdNewAbove: 80 } }) } },
    ]);
  });
});

describe("agent tool hooks in Jarvis sessions (issue #107)", () => {
  test("they are off unless the newest settings doc turns them on: the doc is a whole layer", () => {
    expect(agentHooksOf([])).toBe(false);
    const older = settingsDoc({ agentHooks: true }, "2026-11-10T08:00:00.000Z", "a");
    expect(agentHooksOf([older])).toBe(true);
    const newer = settingsDoc({ rateAskAbove: 25 }, "2026-11-10T09:00:00.000Z", "b");
    expect(agentHooksOf([newer, older])).toBe(false);
  });

  test("a desktop sets them; a remote tab has none (the settings doc is the desktop's, §10 rule 7)", () => {
    const of = (role: "desktop" | "remote") => settingsOf(viewOf({ role, inbox: [settingsDoc({ agentHooks: true })] })).find((each) => each.key === AGENT_HOOKS_KEY);
    expect([of("desktop")?.live, of("desktop")?.source, of("desktop")?.label]).toEqual([true, "set", "Agent tool hooks in Jarvis sessions"]);
    expect(of("remote")).toBeUndefined();
  });

  test("Apply writes them with the values that hold, left out when off, and another change keeps them", () => {
    const view = viewOf({ inbox: [settingsDoc({ usageRules: { askAbove: 70, holdAbove: 95, holdNewAbove: 80 }, keepWorktrees: true })] });
    const hooks = settingsOf(view).find((each) => each.key === AGENT_HOOKS_KEY)!;
    const doc = (fields: object) => ({ kind: "settings", ...fields, at: new Date(NOW).toISOString(), doneAt: null, note: null });
    expect(applySteps(view, stage(EMPTY_DRAFT, hooks, true), NOW)).toEqual([
      { keys: [AGENT_HOOKS_KEY], send: { kind: "doc", doc: doc({ usageRules: { askAbove: 70, holdAbove: 95, holdNewAbove: 80 }, keepWorktrees: true, agentHooks: true }) } },
    ]);
    const on = viewOf({ inbox: [settingsDoc({ usageRules: { askAbove: 80, holdAbove: 95, holdNewAbove: 80 }, agentHooks: true })] });
    const keep = settingsOf(on).find((each) => each.key === KEEP_WORKTREES_KEY)!;
    expect(applySteps(on, stage(EMPTY_DRAFT, keep, true), NOW)).toEqual([
      { keys: [KEEP_WORKTREES_KEY], send: { kind: "doc", doc: doc({ usageRules: { askAbove: 80, holdAbove: 95, holdNewAbove: 80 }, keepWorktrees: true, agentHooks: true }) } },
    ]);
    const off = settingsOf(on).find((each) => each.key === AGENT_HOOKS_KEY)!;
    expect(applySteps(on, stage(EMPTY_DRAFT, off, false), NOW)).toEqual([
      { keys: [AGENT_HOOKS_KEY], send: { kind: "doc", doc: doc({ usageRules: { askAbove: 80, holdAbove: 95, holdNewAbove: 80 } }) } },
    ]);
  });
});

describe("agents at once per machine", () => {
  test("a desktop has one setting per machine; a remote tab has none (§10 rule 7)", () => {
    const hosts = [machine("local", 2), machine("build-box", 1)];
    const keys = (role: "desktop" | "remote") => settingsOf(viewOf({ hosts, role })).filter((each) => each.section === "limits" && each.key.startsWith("agents:"));
    expect(keys("desktop").map((each) => [each.key, each.live, each.source])).toEqual([
      [agentsKey("local"), 2, "default"],
      [agentsKey("build-box"), 1, "set"],
    ]);
    expect(keys("remote")).toEqual([]);
  });

  test("Apply sends one hosts.set with the whole list and the staged machine's number", () => {
    const view = viewOf({ hosts: [machine("local", 2), machine("build-box", 1)] });
    const box = settingsOf(view).find((each) => each.key === agentsKey("build-box"))!;
    const [step] = applySteps(view, stage(EMPTY_DRAFT, box, 3), NOW);
    expect(step?.keys).toEqual([agentsKey("build-box")]);
    expect(step?.send.kind === "request" && step.send.request.type === "hosts.set" ? step.send.request.hosts.map((host) => [host.name, host.settings.agentsAtOnce]) : null).toEqual([
      ["local", 2],
      ["build-box", 3],
    ]);
    expect(refusal(box, 5)).toBe("From 1 to 4 agents at once.");
  });
});

// Bounded resources (board 5.16, the maintainer's decision): builds at once (Auto, 1 … 8) and model calls at once (1 to 8).
describe("builds and model calls at once per machine", () => {
  const places = (name: string, buildsAtOnce: number | null, callsAtOnce: number): HostView => ({ ...hostOf(name), settings: { ...hostOf(name).settings, buildsAtOnce, callsAtOnce } });

  test("a desktop has both settings on each machine, Auto and 4 by default; a remote tab has none", () => {
    const hosts = [places("local", null, 4), places("build-box", 1, 2)];
    const rows = (role: "desktop" | "remote") =>
      settingsOf(viewOf({ hosts, role })).filter((each) => each.key.startsWith("builds:") || each.key.startsWith("calls:")).map((each) => [each.key, each.live, each.source, each.show(each.live)]);
    expect(rows("desktop")).toEqual([
      [buildsKey("local"), null, "default", "Auto"],
      [callsKey("local"), 4, "default", "4"],
      [buildsKey("build-box"), 1, "set", "1"],
      [callsKey("build-box"), 2, "set", "2"],
    ]);
    expect(rows("remote")).toEqual([]);
  });

  test("Apply sends one hosts.set with each staged limit; Auto is null", () => {
    const view = viewOf({ hosts: [places("local", 3, 4), places("build-box", 1, 4)] });
    const of = (key: string) => settingsOf(view).find((each) => each.key === key)!;
    const draft = stage(stage(EMPTY_DRAFT, of(buildsKey("local")), null), of(callsKey("build-box")), 6);
    const [step] = applySteps(view, draft, NOW);
    expect(step?.keys).toEqual([buildsKey("local"), callsKey("build-box")]);
    expect(step?.send.kind === "request" && step.send.request.type === "hosts.set" ? step.send.request.hosts.map((host) => [host.name, host.settings.buildsAtOnce, host.settings.callsAtOnce]) : null).toEqual([
      ["local", null, 4],
      ["build-box", 1, 6],
    ]);
    expect(refusal(of(buildsKey("local")), 9)).toBe("Auto, or from 1 to 8 builds at once.");
    expect(refusal(of(callsKey("local")), 0)).toBe("From 1 to 8 model calls at once.");
    expect(refusal(of(buildsKey("local")), null)).toBeNull();
  });

  test("the stepper's first value is Auto with its number; − at 1 goes back to Auto", () => {
    expect([buildsStepOf(null), buildsStepOf(1), buildsStepOf(8)]).toEqual([0, 1, 8]);
    expect([buildsOfStep(0), buildsOfStep(1), buildsOfStep(8)]).toEqual([null, 1, 8]);
    expect([0, 1, 5].map(buildsWordsWith(3))).toEqual(["Auto (3)", "1", "5"]);
    expect([buildsHint(null, 3), buildsHint(4, 3), buildsHint(1, 4)]).toEqual(["Auto, 1 … 8", "Auto, 1 … 8", "at 1, − gives Auto (4)"]);
  });
});

describe("the meters", () => {
  test("each window's percent and its reset; unknown while it cannot be read; a passed reset reads 0", () => {
    const usage = {
      model: "Opus",
      modelId: "opus",
      effort: null,
      fiveHour: { usedPercentage: 64, resetsAt: new Date(NOW + 60_000).toISOString() },
      sevenDay: null,
      at: new Date(NOW).toISOString(),
    };
    const [five, week] = usageMeters(usage, NOW);
    expect([five.label, five.percent, five.resets.startsWith("resets today ")]).toEqual(["5 hours", 64, true]);
    expect(week).toEqual({ label: "7 days", percent: null, resets: "The usage cannot be read: the rules hold nothing." });
    expect(usageMeters(null, NOW).map((meter) => meter.percent)).toEqual([null, null]);
    expect(usageMeters(usage, NOW + 120_000)[0]).toEqual({ label: "5 hours", percent: 0, resets: "reset" });
  });
});

describe("what holds work now", () => {
  test("each line's Item, its batch by name or loose, and the reason", () => {
    const items = [itemOf("acme-demo-31", { n: 31, title: "Cache the token", batch: "run" } as never), itemOf("acme-demo-108", { n: 108, title: "Fix total rounding" })];
    // Task 17 M1, Ruling R43: the engine's sentences, each with its reason; the row shows the board's word.
    const holds = [
      { item: "acme-demo-31", reason: "waits for a free agent place on This machine", wait: "agent" as const },
      { item: "acme-demo-108", reason: "usage above 95 %: starts wait", wait: "usage" as const },
      { item: "acme-demo-9", reason: "Build box is down", wait: "machineDown" as const },
    ];
    expect(holdRows(viewOf({ items, holds, batchNames: { run: "iteration 12" } }))).toEqual([
      { item: "acme-demo-31", n: "#31", title: "Cache the token", batch: "iteration 12", word: "NO FREE MACHINE", reason: "waits for a free agent place on This machine", repo: "acme/demo" },
      { item: "acme-demo-108", n: "#108", title: "Fix total rounding", batch: "loose", word: "USAGE", reason: "usage above 95 %: starts wait", repo: "acme/demo" },
      { item: "acme-demo-9", n: "acme-demo-9", title: "", batch: null, word: "NO FREE MACHINE", reason: "Build box is down", repo: null },
    ]);
  });
});
