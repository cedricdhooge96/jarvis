import { describe, expect, test } from "vitest";
import { AWAY, AWAY_AFTER_MS, awayChips, awaySummary, awayWords, cameBack, underAway } from "./nextDay";

const NOW = Date.parse("2026-10-31T09:00:00Z");
/** Fri 30 Oct 18:04 in the viewer's own clock, as board 7.1 says it. */
const SINCE = new Date(2026, 9, 30, 18, 4).getTime();
const iso = (ms: number) => new Date(ms).toISOString();

describe("the away clock (D8, P3-E A)", () => {
  test("a gap of an hour or more is a break; a shorter one is not", () => {
    expect(cameBack({ seenAt: NOW - AWAY_AFTER_MS, latched: null, now: NOW })).toBe(NOW - AWAY_AFTER_MS);
    expect(cameBack({ seenAt: NOW - AWAY_AFTER_MS + 1, latched: null, now: NOW })).toBeNull();
  });

  test("a page that never saw the HUD has no break: nothing to compare with", () => {
    expect(cameBack({ seenAt: null, latched: null, now: NOW })).toBeNull();
  });

  test("a break already shown stays until Show or ✕, whatever the last seen time says", () => {
    expect(cameBack({ seenAt: NOW - 1000, latched: SINCE, now: NOW })).toBe(SINCE);
  });
});

describe("what happened while the user was away (board 7.1)", () => {
  const items = [
    { id: "acme-demo-1", history: [{ at: iso(SINCE + 60_000), line: "merged" }] },
    { id: "acme-demo-2", history: [{ at: iso(SINCE - 60_000), line: "merged" }] },
    { id: "acme-demo-3", history: [{ at: iso(SINCE + 120_000), line: "cherry-pick merged" }] },
    { id: "acme-demo-4", history: [{ at: iso(SINCE + 180_000), line: "Worker blocked: tests fail" }] },
    { id: "acme-demo-5", history: [{ at: iso(SINCE - 180_000), line: "Worker blocked: no clone" }] },
    { id: "acme-demo-6", history: [] },
  ];
  const cells = [
    { id: "acme-demo-4", label: "BLOCKED" },
    { id: "acme-demo-5", label: "BLOCKED" },
    { id: "acme-demo-6", label: "MERGE?" },
  ];
  const questions = [
    { item: "acme-demo-6", askedAt: iso(SINCE + 240_000), status: "open" as const },
    { item: "acme-demo-1", askedAt: iso(SINCE + 240_000), status: "answered" as const },
    { item: "acme-demo-2", askedAt: iso(SINCE - 240_000), status: "open" as const },
  ];

  test("counts the merges, the new asks and the new blocks after the break, each Item once", () => {
    const summary = awaySummary(SINCE, { items, cells, questions });
    expect(summary).toEqual({ since: SINCE, merged: ["acme-demo-1", "acme-demo-3"], needsYou: ["acme-demo-6"], blocked: ["acme-demo-4"] });
  });

  test("says it in the board's words", () => {
    const summary = awaySummary(SINCE, { items, cells, questions });
    expect(awayWords(summary, NOW)).toEqual({ since: "since Fri 18:04", merged: "2 merged", needsYou: "1 needs you", blocked: "1 blocked" });
  });

  test("show_filters_the_hive: the away chip shows the Items of the strip only, and goes with another chip", () => {
    const summary = awaySummary(SINCE, { items, cells, questions });
    const ids = [...summary.merged, ...summary.needsYou, ...summary.blocked];
    const hexes = items.map(({ id }) => ({ id, chip: "run" }));
    expect(underAway(hexes, AWAY, ids).map(({ id }) => id)).toEqual(["acme-demo-1", "acme-demo-3", "acme-demo-4", "acme-demo-6"]);
    expect(underAway(hexes, "all", ids)).toHaveLength(6);
    expect(underAway(hexes, "run", null)).toHaveLength(6);
    expect(awayChips([], ids)).toEqual([
      { value: "all", label: "All", short: "All", tone: "live" },
      { value: AWAY, label: "while away · 4", short: "away", tone: "live" },
    ]);
    expect(awayChips([], null)).toEqual([]);
  });
});
