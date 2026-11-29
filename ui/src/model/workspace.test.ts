import { describe, expect, test } from "vitest";
import batchJson from "../../../fixtures/samples/batch.json";
import type { Batch } from "../protocol/generated/Batch";
import type { RepoEntry } from "../protocol/generated/RepoEntry";
import type { Workspace } from "../protocol/generated/Workspace";
import { agentsAtWork, batchesDone, boardErrorOf, connectedRepos, doneToday, hasLiveAgent, isPaused } from "./workspace";

const batch = batchJson as Batch;
const EMPTY: Workspace = { batches: {}, looseBeganAt: null, paused: null };
const withBatches = (...batches: Batch[]): Workspace => ({ ...EMPTY, batches: Object.fromEntries(batches.map((each) => [each.id, each])) });

describe("the workspace's facts", () => {
  test("is paused while the pause stands", () => {
    expect(isPaused({ paused: { at: "2026-10-30T09:55:00Z" } })).toBe(true);
    expect(isPaused(EMPTY)).toBe(false);
    expect(isPaused(null)).toBe(false);
  });

  test("counts the agents at work, and knows a live one (a working or a blocked Worker)", () => {
    const working = { worker: { state: "working" as const, port: null } };
    const blocked = { worker: { state: "blocked" as const, port: null } };
    const idle = { worker: null };

    expect(agentsAtWork([working, blocked, working, idle])).toBe(2);
    // P3 Task 5: a Worker whose start or fix round the pause holds runs no agent (the engine's `paused: ` lead).
    const held = { worker: { state: "working" as const, port: null }, next: "paused: starts after Resume" };
    expect(agentsAtWork([working, held])).toBe(1);
    expect(hasLiveAgent([idle, blocked])).toBe(true);
    expect(hasLiveAgent([idle])).toBe(false);
  });

  // Board 5.1's "done today": a merge line (`merged`, `cherry-pick merged`) since local midnight; a merge only shown
  // ("merged (shown)") or another line is none, and an Item merged twice counts once.
  test("counts the Items merged since local midnight", () => {
    const now = new Date(2026, 9, 30, 10, 0).getTime();
    const at = (date: Date) => date.toISOString();
    const today = at(new Date(2026, 9, 30, 0, 0));
    const yesterday = at(new Date(2026, 9, 29, 23, 59));
    const items = [
      { history: [{ at: today, line: "merged" }] },
      { history: [{ at: today, line: "cherry-pick merged" }, { at: today, line: "merged" }] },
      { history: [{ at: yesterday, line: "merged" }] },
      { history: [{ at: today, line: "merged (shown)" }] },
      {},
    ];

    expect(doneToday(items, now)).toBe(2);
    // The wire's map (time in ms to its line) reads the same.
    expect(doneToday([{ history: { [String(Date.parse(today))]: "merged", [String(Date.parse(yesterday))]: "merged" } }, { history: { [String(Date.parse(yesterday))]: "cherry-pick merged" } }], now)).toBe(1);
    expect(doneToday([], now)).toBe(0);
  });

  test("lists the connected repositories in the order they were connected", () => {
    const at = (connectedAt: string): RepoEntry => ({ state: "confirmed", proposal: null, connectedAt });

    expect(connectedRepos({ "acme/site": at("2026-10-28T09:02:00Z"), "acme/demo": at("2026-10-28T09:00:00Z"), "acme/api": at("2026-10-28T09:00:00Z") })).toEqual([
      "acme/api",
      "acme/demo",
      "acme/site",
    ]);
    expect(connectedRepos(undefined)).toEqual([]);
  });

  test("a live batch's board error shows; a done or closed one's does not", () => {
    expect(boardErrorOf(withBatches({ ...batch, id: "b1", state: "open", boardError: "no such view" }))).toBe("no such view");
    expect(boardErrorOf(withBatches({ ...batch, id: "b1", state: "closed", boardError: "no such view" }))).toBeNull();
    expect(boardErrorOf(EMPTY)).toBeNull();
  });

  test("a batch is done when it turns done: not when first seen done, not when closed, not twice", () => {
    const open = { ...batch, id: "b1", name: "epic #40", state: "open" as const };
    const other = { ...batch, id: "b2", name: "iteration 12", state: "open" as const };

    expect(batchesDone(withBatches(open, other), withBatches({ ...open, state: "done" }, { ...other, state: "closed" }))).toEqual(["epic #40"]);
    expect(batchesDone(withBatches({ ...open, state: "done" }), withBatches({ ...open, state: "done" }))).toEqual([]);
    expect(batchesDone(EMPTY, withBatches({ ...open, state: "done" }))).toEqual([]);
  });
});
