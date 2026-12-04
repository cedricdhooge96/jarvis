import { describe, expect, test } from "vitest";
import type { Usage } from "../protocol/generated/Usage";
import { usageLimitHold } from "./usageLimit";

const NOW = Date.parse("2026-12-03T20:00:00.000Z");
const window = (usedPercentage: number, resetsAt: string) => ({ usedPercentage, resetsAt });
const usage = (fiveHour: Usage["fiveHour"], sevenDay: Usage["sevenDay"] = null): Usage => ({ model: "Opus", modelId: "claude-opus", effort: null, fiveHour, sevenDay, at: "2026-12-03T19:00:00.000Z" });

/*
 * Issue #132: while the usage limit holds starts the header says PAUSED · USAGE LIMIT until <time>. The limit holds
 * while a window reads 100 % and has not reset (the engine's rule, whatever the user's usage rules say). It is derived
 * from the usage reading on the snapshot: no stored state and no protocol change.
 */
describe("the usage limit's hold", () => {
  test("a five-hour window at 100 % that has not reset holds until its reset", () => {
    expect(usageLimitHold(usage(window(100, "2026-12-03T22:00:00.000Z")), NOW)).toEqual({ window: "5h", until: "2026-12-03T22:00:00.000Z" });
  });

  test("a window below 100 % holds nothing", () => {
    expect(usageLimitHold(usage(window(99, "2026-12-03T22:00:00.000Z"), window(40, "2026-12-08T22:00:00.000Z")), NOW)).toBeNull();
  });

  test("a window at 100 % whose reset passed holds nothing", () => {
    expect(usageLimitHold(usage(window(100, "2026-12-03T19:59:00.000Z")), NOW)).toBeNull();
  });

  test("with both windows at the limit, work goes on after the later reset", () => {
    const held = usageLimitHold(usage(window(100, "2026-12-03T22:00:00.000Z"), window(100, "2026-12-05T08:00:00.000Z")), NOW);
    expect(held).toEqual({ window: "7d", until: "2026-12-05T08:00:00.000Z" });
  });

  test("a week at the limit holds although the five hours are free", () => {
    expect(usageLimitHold(usage(window(30, "2026-12-03T22:00:00.000Z"), window(100, "2026-12-05T08:00:00.000Z")), NOW)?.window).toBe("7d");
  });

  test("no reading, or no window, holds nothing", () => {
    expect(usageLimitHold(undefined, NOW)).toBeNull();
    expect(usageLimitHold(usage(null, null), NOW)).toBeNull();
  });
});
