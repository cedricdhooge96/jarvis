import { describe, expect, test } from "vitest";
import { clockTime } from "../time";
import { agentWindowsText, githubFact, RESTART_WAIT_MS, restartEnd } from "./about";

describe("githubFact", () => {
  test("ok reads ok, in the success tone", () => {
    expect(githubFact({ state: "ok" })).toEqual({ text: "ok", tone: "success" });
  });

  test("a limit names its resource and when it lifts, in the attention tone the banner gives it", () => {
    expect(githubFact({ state: "limited", resource: "graphql", until: "2026-10-30T10:05:00Z" })).toEqual({
      text: `limited: graphql until ${clockTime("2026-10-30T10:05:00Z")}`,
      tone: "attention",
    });
  });

  test("unreachable reads its state word and its reason, in the danger tone the banner gives it", () => {
    expect(githubFact({ state: "unreachable", since: "2026-10-30T09:50:00Z", reason: "connection refused" })).toEqual({ text: "unreachable: connection refused", tone: "danger" });
  });

  test("before the first snapshot nothing is read yet, muted: no green ok", () => {
    expect(githubFact(null)).toEqual({ text: "not read yet", tone: "inactive" });
  });
});

describe("agentWindowsText", () => {
  const NOW = Date.parse("2026-10-29T10:30:00Z");
  const agent = {
    model: "Opus 5.5",
    modelId: "claude-opus-5-5",
    effort: "high",
    fiveHour: { usedPercentage: 42, resetsAt: "2026-10-29T12:20:00.000Z" },
    sevenDay: { usedPercentage: 17, resetsAt: "2026-11-02T09:00:00.000Z" },
    at: "2026-10-29T10:28:00.000Z",
  };

  test("the two windows, as the reactor reads them", () => {
    expect(agentWindowsText(agent, NOW)).toBe("5 h: 42 % · 7 d: 17 %");
  });

  test("a window whose reset has passed reads empty, as the reactor's does", () => {
    expect(agentWindowsText({ ...agent, fiveHour: { usedPercentage: 90, resetsAt: "2026-10-29T10:00:00.000Z" } }, NOW)).toBe("5 h: 0 % · 7 d: 17 %");
  });

  test("one window alone", () => {
    expect(agentWindowsText({ ...agent, sevenDay: null }, NOW)).toBe("5 h: 42 %");
  });

  test("none without a window or without an agent: the fact is left out", () => {
    expect(agentWindowsText({ ...agent, fiveHour: null, sevenDay: null }, NOW)).toBeNull();
    expect(agentWindowsText(null, NOW)).toBeNull();
    expect(agentWindowsText(undefined, NOW)).toBeNull();
  });
});

describe("restartEnd", () => {
  const pressed = { generation: 3, at: 1_000 };

  test("a restart waits while the engine is the one it pressed on, or a new one not ready yet", () => {
    expect(restartEnd(pressed, { generation: 3, state: "ready", now: 2_000 })).toBeNull();
    expect(restartEnd(pressed, { generation: 3, state: "restarting", now: 2_000 })).toBeNull();
    expect(restartEnd(pressed, { generation: 4, state: "starting", now: 2_000 })).toBeNull();
  });

  test("it ends once a newer engine is ready", () => {
    expect(restartEnd(pressed, { generation: 4, state: "ready", now: 2_000 })).toBe("ready");
  });

  test("it gives up RESTART_WAIT_MS after the press, 30 s", () => {
    expect(RESTART_WAIT_MS).toBe(30_000);
    expect(restartEnd(pressed, { generation: 3, state: "restarting", now: 1_000 + RESTART_WAIT_MS - 1 })).toBeNull();
    expect(restartEnd(pressed, { generation: 3, state: "restarting", now: 1_000 + RESTART_WAIT_MS })).toBe("timeout");
  });

  test("a newer engine that stopped or is out of date ends it too: nothing will come back by itself; the old one's stop does not", () => {
    expect(restartEnd(pressed, { generation: 3, state: "stopped", now: 2_000 })).toBeNull();
    expect(restartEnd(pressed, { generation: 4, state: "stopped", now: 2_000 })).toBe("stopped");
    expect(restartEnd(pressed, { generation: 4, state: "out-of-date", now: 2_000 })).toBe("stopped");
  });
});
